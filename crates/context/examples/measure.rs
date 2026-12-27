//! Times the index on a real project: `measure <root> <index file> [query]...`
use std::time::Instant;
use tokwisp_context::Index;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [root, db, queries @ ..] = args.as_slice() else {
        return Err("usage: measure <root> <index file> [query]...".into());
    };
    for run in ["first open", "second open"] {
        let t = Instant::now();
        let index = Index::open(root.as_ref(), db.as_ref())?;
        println!("{run}: {:?} {:?}", t.elapsed(), index.stats());
    }
    let index = Index::open(root.as_ref(), db.as_ref())?;
    println!(
        "index size: {} KB",
        std::fs::metadata(db).map_or(0, |m| m.len() / 1024)
    );
    for q in queries {
        let t = Instant::now();
        let hits = index.search(q, 5)?;
        println!("search {q:?}: {:?}", t.elapsed());
        for h in hits {
            println!(
                "  {:.0} {}:{}-{} {:?}",
                h.score,
                h.path.display(),
                h.line,
                h.end,
                h.symbol
            );
        }
        let t = Instant::now();
        let refs = index.references(q, 50)?;
        println!("references: {:?}, {} lines", t.elapsed(), refs.len());
        let t = Instant::now();
        let text = index.context(q, 2000)?;
        println!(
            "context: {:?}, {} tokens\n{text}",
            t.elapsed(),
            tokwisp_tokens::estimate(&text)
        );
    }
    let t = Instant::now();
    let map = index.map(600)?;
    println!("map: {:?}\n{map}", t.elapsed());
    Ok(())
}
