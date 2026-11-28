//! Prints the Rust (candle) student model's reading of each line image as JSON lines.
//! Used by training/parity.py to compare the production runtime with the Python model.
//!
//!   cargo run --release -p scribe-core --example recognize -- <model dir> <image.png>...

use std::path::Path;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((dir, images)) = args.split_first() else {
        eprintln!("usage: recognize <model dir> <image>...");
        std::process::exit(2);
    };
    let started = Instant::now();
    let mut student = scribe_core::infer::Student::load(Path::new(dir), "parity", 128).unwrap_or_else(|e| {
        eprintln!("cannot load model: {e}");
        std::process::exit(1);
    });
    eprintln!("model loaded in {} ms", started.elapsed().as_millis());
    for path in images {
        let img = image::open(path).expect("readable image").into_rgb8();
        let t = Instant::now();
        let text = student.recognize(&img).expect("recognition");
        println!("{}", serde_json::json!({ "image": path, "text": text, "ms": t.elapsed().as_millis() }));
    }
}
