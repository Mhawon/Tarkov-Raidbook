//! Texte lu dans des images : `cargo run --release -p tmo-vision --example read -- image.png…`

use tmo_vision::{Image, Reader};

fn main() {
    let reader = Reader::new().expect("modèles");
    for path in std::env::args().skip(1) {
        let image = image::open(&path).expect("image").to_rgb8();
        let image = Image {
            width: image.width() as usize,
            height: image.height() as usize,
            rgb: image.into_raw(),
        };
        let start = std::time::Instant::now();
        let lines = reader.read_lines(&image).expect("lecture");
        println!("{path} : {:?}", start.elapsed());
        for line in lines {
            let [r, g, b] = line.color;
            let (x, y) = (line.x, line.y);
            println!("  {x:>4} {y:>4} #{r:02x}{g:02x}{b:02x}  {}", line.text);
        }
    }
}
