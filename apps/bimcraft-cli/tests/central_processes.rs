//! Two independent MCP processes working on the same central folder.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::{self, BufRead, BufReader, Write};
    use std::path::Path;
    use std::process::{Child, ChildStdin, Command, Stdio};
    use std::sync::Barrier;
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use bimcraft_core::central::BorrowingReplica;
    use bimcraft_core::central::folder::content_name;
    use serde_json::{Value, json};

    const EXE: &str = env!("CARGO_BIN_EXE_bimcraft-cli");
    const TIMEOUT: Duration = Duration::from_secs(60);

    struct Mcp {
        child: Child,
        stdin: Option<ChildStdin>,
        lines: Receiver<io::Result<String>>,
        reader: Option<JoinHandle<()>>,
        next_id: u64,
    }

    impl Mcp {
        fn start(work: &Path) -> Self {
            let mut child = Command::new(EXE)
                .arg("mcp")
                .current_dir(work)
                .env("BIMCRAFT_PLUGINS", "")
                .env("BIMCRAFT_PYADDINS", work.join("pyaddins"))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::inherit())
                .spawn()
                .unwrap();
            let stdin = child.stdin.take().unwrap();
            let stdout = child.stdout.take().unwrap();
            let (send, lines) = mpsc::channel();
            let mut mcp = Self { child, stdin: Some(stdin), lines, reader: None, next_id: 1 };
            mcp.reader = Some(thread::spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let failed = line.is_err();
                    if send.send(line).is_err() || failed {
                        break;
                    }
                }
            }));
            let init = mcp.request(
                "initialize",
                json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "integration-test", "version": "1"}}),
            );
            assert_eq!(init["protocolVersion"], "2025-06-18");
            mcp.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
            mcp
        }

        fn send(&mut self, message: &Value) {
            let stdin = self.stdin.as_mut().unwrap();
            writeln!(stdin, "{message}").unwrap();
            stdin.flush().unwrap();
        }

        fn request(&mut self, method: &str, params: Value) -> Value {
            let id = self.next_id;
            self.next_id += 1;
            self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
            let line = self.lines.recv_timeout(TIMEOUT).unwrap_or_else(|why| panic!("{method}, request {id}: {why}")).unwrap();
            let reply: Value = serde_json::from_str(&line).unwrap_or_else(|why| panic!("{method}, request {id}: {why}: {line}"));
            assert_eq!(reply["jsonrpc"], "2.0");
            assert_eq!(reply["id"], id, "{method}: {reply}");
            assert!(reply.get("error").is_none(), "{method}: {reply}");
            reply["result"].clone()
        }

        fn tool(&mut self, name: &str, args: Value) -> Value {
            let reply = self.request("tools/call", json!({"name": name, "arguments": args}));
            assert_ne!(reply["isError"], true, "{name}: {reply}");
            assert_eq!(reply["content"][0]["type"], "text", "{name}: {reply}");
            let text = reply["content"][0]["text"].as_str().unwrap();
            serde_json::from_str(text).unwrap_or_else(|why| panic!("{name}: {why}: {text}"))
        }

        fn execute(&mut self, command: &str, params: Value) -> Value {
            self.tool("execute", json!({"command": command, "params": params}))
        }

        fn move_wall(&mut self, id: u64, dy: i64) {
            self.execute("move", json!({"ids": [id], "by": [0, dy]}));
        }

        fn walls(&mut self, ids: [u64; 2]) -> [(String, f64); 2] {
            let reply = self.tool("query_elements", json!({"category": "wall"}));
            let rows = reply["elements"].as_array().unwrap();
            assert_eq!(rows.len(), 2, "{reply}");
            ids.map(|id| {
                let wall = rows.iter().find(|row| row["id"] == id).unwrap();
                (wall["guid"].as_str().unwrap().to_string(), wall["start"][1].as_f64().unwrap())
            })
        }

        fn finish(mut self) {
            drop(self.stdin.take());
            assert!(matches!(self.lines.recv_timeout(TIMEOUT), Err(RecvTimeoutError::Disconnected)), "MCP did not stop on EOF");
            assert!(self.child.wait().unwrap().success());
        }
    }

    impl Drop for Mcp {
        fn drop(&mut self) {
            drop(self.stdin.take());
            if !matches!(self.child.try_wait(), Ok(Some(_))) {
                let _ = self.child.kill();
            }
            let _ = self.child.wait();
            if let Some(reader) = self.reader.take() {
                let _ = reader.join();
            }
        }
    }

    fn push_together(a: &mut Mcp, b: &mut Mcp, base: u64) -> [Value; 2] {
        for replica in [&mut *a, &mut *b] {
            let status = replica.tool("central_status", json!({}));
            assert_eq!(status["version"], base, "{status}");
            assert_eq!(status["head_version"], base, "{status}");
            assert_eq!(status["pending_lines"], 1, "{status}");
        }

        let ready = Barrier::new(2);
        thread::scope(|scope| {
            let first = scope.spawn(|| {
                ready.wait();
                a.tool("central_push", json!({}))
            });
            ready.wait();
            let second = b.tool("central_push", json!({}));
            [first.join().unwrap(), second]
        })
    }

    #[test]
    fn concurrent_mcp_pushes_rebase_disjoint_moves_and_keep_a_conflict_pending() {
        let temp = tempfile::tempdir().unwrap();
        let work = temp.path().canonicalize().unwrap();
        let folder = work.join("central");
        fs::create_dir(&folder).unwrap();
        let mut a = Mcp::start(&work);
        let mut b = Mcp::start(&work);
        assert_ne!(a.child.id(), b.child.id());

        let authors = ["writer-a", "writer-b"];
        let created = a.tool("central_create", json!({"folder": folder, "author": authors[0]}));
        assert_eq!(created["version"], 0);
        let walls = [1000, 6000].map(|y| a.execute("wall", json!({"points": [[0, y], [4000, y]]}))["ids"][0].as_u64().unwrap());
        assert_eq!(a.tool("central_push", json!({}))["accepted"]["version"], 1);
        let opened = b.tool("central_open", json!({"folder": folder, "author": authors[1]}));
        assert_eq!(opened["version"], 1);
        assert_ne!(created["writer"].as_str().unwrap(), opened["writer"].as_str().unwrap());

        a.move_wall(walls[0], 100);
        b.move_wall(walls[1], 200);
        let replies = push_together(&mut a, &mut b, 1);
        let [first, second] = if replies[0]["accepted"]["version"] == 2 { [0, 1] } else { [1, 0] };
        assert_eq!(replies[first]["accepted"]["version"], 2, "{replies:?}");
        assert_eq!(replies[first]["accepted"]["rebased_over"], json!([]));
        assert_eq!(replies[second]["accepted"]["version"], 3, "{replies:?}");
        assert_eq!(replies[second]["accepted"]["rebased_over"], json!([[2, authors[first]]]));

        for replica in [&mut a, &mut b] {
            assert_eq!(replica.tool("central_pull", json!({}))["version"], 3);
        }
        let synced = a.walls(walls);
        assert_eq!(b.walls(walls), synced);
        assert_eq!([synced[0].1, synced[1].1], [1100.0, 6200.0]);

        a.move_wall(walls[0], 30);
        b.move_wall(walls[0], 70);
        let [a_reply, b_reply] = push_together(&mut a, &mut b, 3);
        let (winner, loser, accepted, rejected, author, expected_y, local_y) = if a_reply.get("accepted").is_some() {
            (&mut a, &mut b, a_reply, b_reply, authors[0], 1130.0, 1170.0)
        } else {
            (&mut b, &mut a, b_reply, a_reply, authors[1], 1170.0, 1130.0)
        };
        assert_eq!(accepted["accepted"]["version"], 4, "{accepted}");
        let conflict = &rejected["rejected"]["Conflict"];
        assert_eq!(conflict["with"], json!([[4, author]]), "{rejected}");
        assert_eq!(conflict["guids"], json!([synced[0].0]), "{rejected}");
        assert!(rejected.get("accepted").is_none(), "{rejected}");
        let pending = loser.tool("central_status", json!({}));
        assert_eq!(pending["version"], 3);
        assert_eq!(pending["head_version"], 4);
        assert_eq!(pending["pending_lines"], 1);
        let log = loser.tool("central_changes", json!({"since": 3, "kind": "commit"}));
        let changes = log["changes"].as_array().unwrap();
        assert_eq!(changes.len(), 1, "{log}");
        assert_eq!((changes[0]["version"].as_u64(), changes[0]["author"].as_str()), (Some(4), Some(author)));
        assert_eq!(winner.walls(walls)[0].1, expected_y);
        assert_eq!(loser.walls(walls)[0].1, local_y, "the rejected move remains visible in its local copy");
        assert_eq!(loser.tool("central_discard", json!({}))["version"], 4);
        assert_eq!(loser.walls(walls), winner.walls(walls));

        a.finish();
        b.finish();
    }

    #[test]
    fn automatic_borrowing_blocks_same_named_mcp_writer_until_sync_releases() {
        let temp = tempfile::tempdir().unwrap();
        let work = temp.path().canonicalize().unwrap();
        let folder = work.join("central");
        fs::create_dir(&folder).unwrap();
        let mut mcp = Mcp::start(&work);
        const AUTHOR: &str = "same display name";

        let created = mcp.tool("central_create", json!({"folder": folder, "author": AUTHOR}));
        assert_eq!(created["version"], 0);
        let walls = [1000, 6000].map(|y| mcp.execute("wall", json!({"points": [[0, y], [4000, y]]}))["ids"][0].as_u64().unwrap());
        assert_eq!(mcp.tool("central_push", json!({}))["accepted"]["version"], 1);

        let mut desktop = BorrowingReplica::open_at(&folder, AUTHOR).unwrap();
        assert_ne!(created["writer"].as_str().unwrap(), desktop.folder().writer());

        desktop.run("move", &json!({"ids": [walls[0]], "by": [0, 100]})).unwrap();
        let lease = desktop.folder().leases().get(&desktop.replica().model().elements.guid(walls[0]).unwrap()).unwrap();
        assert_eq!(lease.writer, desktop.folder().writer());
        assert_eq!(lease.version, 2);
        mcp.move_wall(walls[0], 200);
        let rejected = mcp.tool("central_push", json!({}));
        assert!(rejected["rejected"]["Held"].is_object(), "{rejected}");
        assert_eq!(mcp.tool("central_status", json!({}))["pending_lines"], 1);

        let synced = desktop.sync().unwrap().unwrap();
        assert_eq!(synced.accepted.version, 3);
        assert_eq!(synced.release.unwrap(), 4);
        mcp.execute("undo", json!({}));
        assert_eq!(mcp.tool("central_pull", json!({}))["version"], 4);
        mcp.move_wall(walls[0], 50);
        let accepted = mcp.tool("central_push", json!({}));
        assert_eq!(accepted["accepted"]["version"], 5, "{accepted}");
        assert_eq!(mcp.walls(walls).map(|(_, y)| y), [1150.0, 6000.0]);

        mcp.finish();
    }

    #[test]
    fn another_mcp_process_reads_the_published_import_after_the_source_is_removed() {
        const NAME: &str = "Shared Diagonal";
        const PAT: &[u8] = b"*Shared Diagonal, shared\n45, 0,0, 0,3.175\n";

        let temp = tempfile::tempdir().unwrap();
        let work = temp.path().canonicalize().unwrap();
        let folder = work.join("central");
        let publisher = work.join("publisher");
        let reader = work.join("reader");
        fs::create_dir(&publisher).unwrap();
        fs::create_dir(&reader).unwrap();
        let source = publisher.join("floor.PAT");
        fs::write(&source, PAT).unwrap();
        let shared = format!("files/{}", content_name(PAT, "pat").unwrap());

        let mut a = Mcp::start(&publisher);
        let mut b = Mcp::start(&reader);
        assert_ne!(a.child.id(), b.child.id());
        assert_eq!(a.tool("central_create", json!({"folder": folder, "author": "publisher"}))["version"], 0);
        assert_eq!(b.tool("central_open", json!({"folder": folder, "author": "reader"}))["version"], 0);

        let imported = a.execute("import_fill_patterns", json!({"path": source}));
        assert_eq!(imported["imported"], json!([NAME]), "{imported}");
        fs::remove_file(&source).unwrap();
        assert!(!folder.join(&shared).exists(), "the pending import is private");

        let push = a.tool("central_push", json!({}));
        assert_eq!(push["accepted"]["version"], 1, "{push}");
        assert_eq!(fs::read(folder.join(&shared).join("entry.pat")).unwrap(), PAT);
        assert_eq!(b.tool("central_pull", json!({}))["version"], 1);
        let patterns = b.execute("fill_pattern", json!({}));
        assert_eq!(patterns["patterns"][NAME]["lines"][0]["angle"], 45.0);
        assert_eq!(patterns["patterns"][NAME]["lines"][0]["spacing"], 3.175);

        let reread = b.execute("import_fill_patterns", json!({"path": shared, "replace": true}));
        assert_eq!(reread["imported"], json!([NAME]), "{reread}");
        assert_eq!(b.tool("central_status", json!({}))["pending_lines"], 0);

        a.finish();
        b.finish();
    }
}
