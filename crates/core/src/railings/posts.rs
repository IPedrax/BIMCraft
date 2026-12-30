//! The kinds of post one railing type has: the usual one, wherever no other stands, and others with places of their own, a
//! bigger newel at a stair's foot say ([`PostPart::stands`]).

use super::{Line, Stretch, cap, post_places, section};
use crate::model::{PostKind, PostPart, PostStand, RailingType};

/// The kinds of post among `posts` with places of their own, and which part each is.
fn own(posts: &[PostPart]) -> impl Iterator<Item = (usize, &PostPart)> {
    posts.iter().enumerate().filter(|(_, p)| p.kind == PostKind::Post && !p.stands.is_empty())
}

/// The usual post of `posts`, and which part it is.
pub(super) fn usual(posts: &[PostPart]) -> Option<(usize, &PostPart)> {
    posts.iter().enumerate().find(|(_, p)| p.kind == PostKind::Post && p.stands.is_empty())
}

/// The places no kind of post in `posts` has to itself: what one more may take.
pub fn free(posts: &[PostPart]) -> Vec<PostStand> {
    PostStand::ALL.into_iter().filter(|x| !own(posts).any(|(_, p)| p.stands.contains(x))).collect()
}

/// The kind of post at a railing's start; none where it has none there.
pub(super) fn at_start(posts: &[PostPart]) -> Option<&PostPart> {
    let there = own(posts).find(|(_, p)| p.stands.contains(&PostStand::Start));
    there.or_else(|| usual(posts).filter(|(_, p)| !p.skip_ends)).map(|x| x.1)
}

/// Where each kind of post stands along `line`, by which part it is. Two kinds that would run into each other, or their caps
/// (`cap`: how wide a post's is), leave one: the one at the railing's start or end, else the one with places of its own, of two such the one listed first.
pub(super) fn places(
    posts: &[PostPart],
    cap: &dyn Fn(&PostPart) -> f64,
    line: &Line,
    stations: &[f64],
    stretches: &[Stretch],
) -> Vec<(usize, Vec<f64>)> {
    let len = line.length();
    let deep = |p: &PostPart| section(p.shape, p.width, p.depth);
    let near = |a: &PostPart, b: &PostPart| ((deep(a) + deep(b)) / 2.0).max((cap(a) + cap(b)) / 2.0);
    // Of one kind, under one cap where two would run into each other, as round a narrow well.
    let of = |p: &PostPart, taken: &[PostStand], others: &[(f64, f64)]| {
        cap::shared(post_places(p, deep(p), line, stations, stretches, (taken, others)), cap(p), len)
    };
    let mut stood: Vec<(usize, &PostPart, f64)> = Vec::new();
    for (i, p) in own(posts) {
        let taken: Vec<PostStand> = PostStand::ALL.into_iter().filter(|x| !p.stands.contains(x)).collect();
        stood.extend(of(p, &taken, &[]).into_iter().map(|s| (i, p, s)));
    }
    // The usual one's at the ends too, where it has them: no other kind takes those by standing near.
    let common = usual(posts);
    if let Some((i, p)) = common.filter(|(_, p)| !p.skip_ends) {
        let ends = [(PostStand::Start, 0.0), (PostStand::End, len)];
        stood.extend(ends.into_iter().filter(|(x, _)| !own(posts).any(|(_, q)| q.stands.contains(x))).map(|(_, s)| (i, p, s)));
    }
    // The ones at the ends first: they stay where they are.
    stood.sort_by_key(|(_, _, s)| *s >= 1.0 && *s <= len - 1.0);
    let mut kept: Vec<(usize, &PostPart, f64)> = Vec::with_capacity(stood.len());
    for (i, p, s) in stood {
        if kept.iter().all(|(j, q, at)| *j == i || (at - s).abs() >= near(p, q)) {
            kept.push((i, p, s));
        }
    }
    let mut out: Vec<(usize, Vec<f64>)> = Vec::new();
    for (i, _) in own(posts) {
        let mut at: Vec<f64> = kept.iter().filter(|(j, ..)| *j == i).map(|x| x.2).collect();
        at.sort_by(f64::total_cmp);
        out.push((i, at));
    }
    if let Some((i, p)) = common {
        let taken: Vec<PostStand> = own(posts).flat_map(|(_, q)| q.stands.iter().copied()).collect();
        let others: Vec<(f64, f64)> = kept.iter().filter(|(j, ..)| *j != i).map(|(_, q, s)| (*s, near(p, q))).collect();
        out.push((i, of(p, &taken, &others)));
    }
    out.sort_by_key(|x| x.0);
    out
}

/// The rules on the kinds of post of railing type `t` (`who` in what is said): one usual post at most, each place one kind's.
pub(super) fn check(who: &str, t: &RailingType) -> Result<(), String> {
    let mut usual: Option<&str> = None;
    let mut taken: Vec<(PostStand, &str)> = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    for p in &t.posts {
        let what = format!("{who} {} `{}`", if p.kind == PostKind::Post { "post" } else { "baluster" }, p.name);
        if p.kind == PostKind::Baluster {
            if !p.stands.is_empty() {
                return Err(format!("{what}: only a post has places of its own (`stands`)"));
            }
            continue;
        }
        if !names.insert(p.name.as_str()) {
            return Err(format!(
                "{who}: two kinds of post are named `{}`; name each once, as a change by hand finds its post by name",
                p.name
            ));
        }
        if p.stands.is_empty() {
            if let Some(first) = usual.replace(&p.name) {
                return Err(format!(
                    "{who}: `{first}` and `{}` are both its usual post; say where one of them stands instead (`stands`: start, end, landings, corners)",
                    p.name
                ));
            }
            continue;
        }
        for &x in &p.stands {
            if let Some((_, other)) = taken.iter().find(|(y, _)| *y == x) {
                return Err(if *other == p.name {
                    format!("{what}: `{}` is twice in its `stands`", x.id())
                } else {
                    format!("{who}: `{other}` and `{}` both stand at `{}`; each place has one kind of post", p.name, x.id())
                });
            }
            taken.push((x, &p.name));
        }
        if p.spacing != 0.0 || p.steps > 0 || p.skip_ends || p.skip_landings || p.flight_ends {
            return Err(format!(
                "{what}: it stands at the places in its `stands` only; `spacing`, `steps`, `skip_ends`, `skip_landings` and `flight_ends` are the usual post's"
            ));
        }
        if p.start_family.is_some() || p.end_family.is_some() {
            return Err(format!("{what}: `start_family` and `end_family` are the usual post's; this one's `family` shapes it"));
        }
    }
    for p in t.posts.iter().filter(|p| p.kind == PostKind::Post) {
        for (x, set, key) in
            [(PostStand::Start, p.start_family.is_some(), "start_family"), (PostStand::End, p.end_family.is_some(), "end_family")]
        {
            if let Some((_, other)) = taken.iter().find(|(y, _)| set && *y == x) {
                return Err(format!("{who}: `{other}` stands at the {}, so `{}` has no `{key}` there; take it off", x.id(), p.name));
            }
        }
    }
    Ok(())
}
