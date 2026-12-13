//! Two independent MCP processes working on the same central folder.

#[cfg(test)]
mod tests {
    use std::io::{self, BufRead, BufReader, Write};
    use std::path::Path;
    use std::process::{Child, ChildStdin, Command, Stdio};
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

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

    #[test]
    fn central_mcp_processes_rebase_disjoint_moves_and_keep_a_rejected_move_pending() {
        let temp = tempfile::tempdir().unwrap();
        let work = temp.path().canonicalize().unwrap();
        let folder = work.join("central");
        std::fs::create_dir(&folder).unwrap();
        let mut a = Mcp::start(&work);
        let mut b = Mcp::start(&work);
        assert_ne!(a.child.id(), b.child.id());

        let created = a.tool("central_create", json!({"folder": folder, "author": "writer-a"}));
        assert_eq!(created["version"], 0);
        let walls = [1000, 6000].map(|y| a.execute("wall", json!({"points": [[0, y], [4000, y]]}))["ids"][0].as_u64().unwrap());
        assert_eq!(a.tool("central_push", json!({}))["accepted"]["version"], 1);
        let opened = b.tool("central_open", json!({"folder": folder, "author": "writer-b"}));
        assert_eq!(opened["version"], 1);
        assert_ne!(created["writer"].as_str().unwrap(), opened["writer"].as_str().unwrap());

        a.move_wall(walls[0], 100);
        b.move_wall(walls[1], 200);
        let first = a.tool("central_push", json!({}));
        assert_eq!(first["accepted"]["version"], 2);
        assert_eq!(first["accepted"]["rebased_over"], json!([]));
        let stale = b.tool("central_status", json!({}));
        assert_eq!(stale["version"], 1);
        assert_eq!(stale["head_version"], 2);
        assert_eq!(stale["pending_lines"], 1);
        let second = b.tool("central_push", json!({}));
        assert_eq!(second["accepted"]["version"], 3);
        assert_eq!(second["accepted"]["rebased_over"], json!([[2, "writer-a"]]));

        assert_eq!(a.tool("central_pull", json!({}))["version"], 3);
        let synced = a.walls(walls);
        assert_eq!(b.walls(walls), synced);
        assert_eq!([synced[0].1, synced[1].1], [1100.0, 6200.0]);

        a.move_wall(walls[0], 30);
        b.move_wall(walls[0], 70);
        let winner = a.tool("central_push", json!({}));
        assert_eq!(winner["accepted"]["version"], 4);
        let loser = b.tool("central_push", json!({}));
        let conflict = &loser["rejected"]["Conflict"];
        assert_eq!(conflict["with"], json!([[4, "writer-a"]]), "{loser}");
        assert_eq!(conflict["guids"], json!([synced[0].0]), "{loser}");
        assert!(loser.get("accepted").is_none(), "{loser}");
        let pending = b.tool("central_status", json!({}));
        assert_eq!(pending["version"], 3);
        assert_eq!(pending["head_version"], 4);
        assert_eq!(pending["pending_lines"], 1);
        let log = b.tool("central_changes", json!({"since": 3, "kind": "commit"}));
        let changes = log["changes"].as_array().unwrap();
        assert_eq!(changes.len(), 1, "{log}");
        assert_eq!((changes[0]["version"].as_u64(), changes[0]["author"].as_str()), (Some(4), Some("writer-a")));
        assert_eq!(a.walls(walls)[0].1, 1130.0);
        assert_eq!(b.walls(walls)[0].1, 1170.0, "the rejected move remains visible in its local copy");

        a.finish();
        b.finish();
    }
}
