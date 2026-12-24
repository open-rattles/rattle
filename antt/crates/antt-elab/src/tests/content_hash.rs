// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

//! A module's content hash is of what its readers can see of it, and of nothing else ([`crate::artifact::content_hash`]).

use crate::session::{
    AcceptedAxioms, Cache, CheckOptions, Fault, FaultAt, MemoryModules, NotUsed, RecordUse,
    Verdict, check_with, check_with_fault,
};

const M: &str = "pub data B : Type 0 where\n  t : B\n\nabbrev pub g : B\ng = t\n\nabbrev pub after : B\nafter = t\n";
const R: &str = "from M use B, after\n\nabbrev r : B\nr = after\n";

/// `R`, which imports `M` with the text `m`, checked over the cache `dir`: the content hash in the file that the run
/// leaves of `M`, and what the run did about the record of `M`'s `g`.
fn content_of_m(dir: &std::path::Path, m: String, fault: Option<Fault>) -> (String, RecordUse) {
    let cache = Cache {
        dir: dir.to_path_buf(),
        threads: 0,
    };
    let path = cache.path_of("M");
    let record = antt_terms::with_large_stack(move |stack| {
        let options = CheckOptions {
            cache: Some(cache),
            ..CheckOptions::on(stack)
        };
        let mut files = MemoryModules([("M".to_string(), m)].into_iter().collect());
        let c = match fault {
            Some(fault) => check_with_fault(R, "R", &mut files, options, fault),
            None => check_with(R, "R", &mut files, options),
        };
        assert_eq!(c.verdict(), Verdict::Accepted);
        let m = c.modules.iter().find(|m| m.name == "M").expect("M");
        let g = m.decls.iter().find(|d| d.name == "g").expect("g");
        g.record.clone()
    });
    let file = std::fs::read(path).expect("M's cached file");
    let header = crate::artifact::Header::parse(&file).expect("a header");
    (header.stated.content, record)
}

/// An id that the kernel spent on an item that was withdrawn is nothing that a reader sees. Here the record of `g` is
/// declined once its items are in. They are withdrawn and `g` is elaborated, so `g` and `after` get higher ids than in
/// the first run. Their places among `M`'s definitions are the same.
#[test]
fn a_definition_s_place_does_not_count_ids_that_were_spent() {
    let dir = std::env::temp_dir().join(format!("antt-content-hash-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (first, _) = content_of_m(&dir, M.to_string(), None);
    let fault = Fault {
        declaration: "g".to_string(),
        at: FaultAt::InstallLimit,
    };
    // (the comment has `M` elaborated again, from its records)
    let (second, record) = content_of_m(&dir, format!("{M}-- a comment\n"), Some(fault));
    let declined = matches!(
        record,
        RecordUse::NotInstalled {
            why: NotUsed::Declined(_),
            ..
        }
    );
    assert!(declined, "{record:?}");
    assert_eq!(second, first);
    let _ = std::fs::remove_dir_all(&dir);
}

/// [`crate::items::KernelItems::hash_of_all_beneath`] of `R.r`, whose type names `M.g`, after a check of `R` over `M` with the text `m`.
fn beneath_r(m: &str, r: &str, cache: Option<Cache>) -> Option<antt_text::hash::Digest> {
    let texts = [("M", m), ("R", r)].map(|(name, text)| (name.to_string(), text.to_string()));
    antt_terms::with_large_stack(move |stack| {
        let options = CheckOptions {
            session_wanted: cache.is_none(),
            cache,
            ..CheckOptions::on(stack)
        };
        let mut files = MemoryModules(texts.into_iter().collect());
        let c = crate::session::check_modules(&["R".to_string()], &mut files, options);
        let c = c.expect("the session opens");
        assert!(c.accepted());
        let items = crate::items::KernelItems::of(&c.globals);
        assert_eq!(items.hash_of_all_beneath(&c.table, "R.none"), None);
        items.hash_of_all_beneath(&c.table, "R.r")
    })
}

#[test]
fn the_hash_of_all_beneath_an_item_moves_with_what_it_mentions_and_is_not_made_without_a_body() {
    let m = |g: &str, other: &str| {
        format!(
            "pub data B : Type 0 where\n  t : B\n  f : B\n\npub g : B\ng = {g}\n\npub other : B\nother = {other}\n"
        )
    };
    let r = "from M use B, g\n\nr : Id B g g\nr = refl\n";
    let first = beneath_r(&m("t", "t"), r, None);
    assert!(first.is_some());
    assert_eq!(beneath_r(&m("t", "f"), r, None), first);
    assert_ne!(beneath_r(&m("f", "t"), r, None), first);
    // (over a cache, for a caller that wants no session, the abstract `g` enters by its type alone)
    let dir = std::env::temp_dir().join(format!("antt-all-beneath-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cache = || {
        let (dir, threads) = (dir.clone(), 0);
        Some(Cache { dir, threads })
    };
    assert_eq!(beneath_r(&m("t", "t"), r, cache()), first);
    let edited = format!("{r}\ns : B\ns = g\n");
    assert_eq!(beneath_r(&m("t", "t"), &edited, cache()), None);
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------------------------------------ what an axiom says

/// Two axioms, the second over an `abbrev` and, under that, a definition that is shut.
pub(super) const LOW: &str = "\
pub data N : Type 0 where
  zero : N
  suc : N → N

pub data Le : N → N → Type 0 where
  zero-le : (n : N) → Le zero n
  suc-le : (n m : N) → Le n m → Le (suc n) (suc m)

pub room : N
room = suc zero

abbrev pub Fits : N → Type 0
Fits got = Le got room

axiom pub read : N

-- what the manual promises
axiom pub read-fits : Fits read

pub beside : N
beside = zero
";

/// [`LOW`] with `to` in place of its one `from`.
pub(super) fn low_with(from: &str, to: &str) -> String {
    assert_eq!(LOW.matches(from).count(), 1, "PREMISE: {from}");
    LOW.replace(from, to)
}

/// [`crate::items::KernelItems::says`] of `Low.read` and `Low.read-fits`, after a check of `Low` with the text `low` and no cache.
pub(super) fn says_of(low: &str) -> [String; 2] {
    let text = low.to_string();
    antt_terms::with_large_stack(move |stack| {
        let names = ["Low.read", "Low.read-fits"];
        let axioms = AcceptedAxioms::Only(names.map(String::from).to_vec());
        let options = CheckOptions {
            axioms,
            ..CheckOptions::on(stack)
        };
        let mut files = MemoryModules([("Low".to_string(), text)].into_iter().collect());
        let c = crate::session::check_modules(&["Low".to_string()], &mut files, options);
        let c = c.expect("the session opens");
        let its = c.module("Low").expect("reported").verdict();
        assert_eq!(its, Verdict::AcceptedWithAxioms);
        let items = crate::items::KernelItems::of(&c.globals);
        assert_eq!(items.says("Low.none"), None);
        names.map(|name| items.says(name).expect("the session holds all").to_hex())
    })
}

/// What moves the hash is what moves the meaning: the axiom's own type, a definition that it opens to, the body of one that is shut, a constructor. Nothing else does.
#[test]
fn what_an_axiom_says_moves_with_its_meaning_and_with_nothing_else() {
    let first = says_of(LOW);
    let moved = |low: &str| {
        let now = says_of(low);
        [now[0] != first[0], now[1] != first[1]]
    };
    for (from, to) in [
        ("read-fits : Fits read", "read-fits : Fits (suc read)"),
        ("Fits got = Le got room", "Fits got = Le (suc got) room"),
        ("room = suc zero", "room = zero"),
        (
            "zero-le : (n : N) → Le zero n",
            "zero-le : (n m : N) → Le m n",
        ),
    ] {
        assert_eq!(moved(&low_with(from, to)), [false, true], "{to}");
    }
    // (what lies under both)
    let more = low_with("  suc : N → N\n", "  suc : N → N\n  other : N\n");
    let more = more.replace("  suc-le : ", "  other-le : Le other other\n  suc-le : ");
    assert_eq!(moved(&more), [true, true], "a constructor");
    for (from, to) in [
        ("-- what the manual promises\n", ""),
        ("Fits got = Le got room", "Fits it = Le it room"),
        ("beside = zero", "beside = suc zero"),
        (
            "pub room : N\nroom = suc zero\n\n",
            "pub before : N\nbefore = zero\n\npub room : N\nroom = suc zero\n\n",
        ),
    ] {
        assert_eq!(moved(&low_with(from, to)), [false, false], "{to}");
    }
}

/// The form that `docs/tooling.md` gives, made here of the content hashes alone: of an item, those of its own and the hashes of what it mentions, made so.
#[test]
fn what_an_axiom_says_is_made_as_the_docs_have_it() {
    use antt_terms::{Globals, globals::ItemRef};
    use antt_text::digest::Hashed;
    fn made(g: &Globals, it: ItemRef) -> antt_text::hash::Digest {
        let own = match it {
            ItemRef::Def(d) => vec![g.iface_hash(d), g.body_hash(d)],
            ItemRef::Data(x) => vec![g.data_hash(x)],
            ItemRef::Record(r) => vec![g.record_hash(r)],
        };
        let name = |it: &ItemRef| g.items().name_of(*it).expect("held").to_string();
        let mut below = std::collections::BTreeMap::new();
        below.extend((g.mentions_of(it).iter()).map(|m| (name(m), made(g, *m))));
        let text = |of: &[u8]| [&(of.len() as u64).to_le_bytes()[..], of].concat();
        let mut all = text(b"antt says 1");
        all.extend((own.len() as u64).to_le_bytes());
        own.iter()
            .for_each(|it| all.extend(text(&it.expect("held").0)));
        all.extend((below.len() as u64).to_le_bytes());
        (below.iter())
            .for_each(|(name, it)| all.extend([text(name.as_bytes()), text(&it.0)].concat()));
        antt_text::hash::Sha256::digest(&all)
    }
    let mut files = MemoryModules([("Low".to_string(), LOW.to_string())].into_iter().collect());
    antt_terms::with_large_stack(move |stack| {
        let c = crate::session::check_modules(
            &["Low".to_string()],
            &mut files,
            CheckOptions::on(stack),
        );
        let g = &c.expect("the session opens").globals;
        let axiom = ItemRef::Def(g.lookup("Low.read-fits").expect("declared"));
        let says = crate::items::KernelItems::of(g).says("Low.read-fits");
        assert_eq!(says, Some(made(g, axiom)));
    });
}
