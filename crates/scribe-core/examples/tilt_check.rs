//! Administrator diagnostic: measures the tilt of every page in a library without changing it.
//!
//!   cargo run --release -p scribe-core --example tilt_check -- C:\ScribeData [folder for straightened previews]

use scribe_core::{deskew, library, render, Store};

fn main() {
    let root = std::env::args().nth(1).map(std::path::PathBuf::from).unwrap_or_else(Store::default_root);
    let store = Store::open(&root).expect("open library");
    for letter in library::library(&store).expect("library").letters {
        for p in &letter.pages {
            let loc = store.page_location(&p.page_id).expect("page");
            let img = render::cached_page(&store.cache_dir(), &p.page_id, &loc, 1000).expect("render");
            let base = render::apply_transform(img, p.rotation, 0.0, p.crop, &[]);
            let started = std::time::Instant::now();
            let angle = deskew::estimate(&base);
            let profile = deskew::estimate_profile(&base);
            println!("  straightening: {profile:?}");
            if let (Some(s), Some(out)) = (&profile, std::env::args().nth(2)) {
                deskew::straighten(&base, s.skew, &s.profile).save(std::path::Path::new(&out).join(format!("straightened-{}.png", p.page_id))).ok();
            }
            println!(
                "{} p.{}: current straightening {:+.2}°, measured tilt correction {}, {} ms",
                letter.id,
                p.page_number,
                p.skew,
                angle.map(|a| format!("{a:+.2}°")).unwrap_or_else(|| "none needed".into()),
                started.elapsed().as_millis()
            );
        }
    }
}
