use retro3do_front::image::Image;
fn main() {
    let path = std::env::args().nth(1).unwrap();
    let lba: u64 = std::env::args().nth(2).unwrap().parse().unwrap();
    let mut img = Image::open(&path).unwrap();
    let mut buf = [0u8; 2048];
    img.read_sector(lba, &mut buf).unwrap();
    for (i, ch) in buf.chunks(32).enumerate() {
        let ascii: String = ch
            .iter()
            .map(|&b| {
                if b.is_ascii_graphic() || b == b' ' {
                    b as char
                } else {
                    '.'
                }
            })
            .collect();
        println!("{:04x}: {}", i * 32, ascii);
    }
}
