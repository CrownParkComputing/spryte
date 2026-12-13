use retro3do_front::image::Image;
fn main() {
    let path = std::env::args().nth(1).unwrap();
    let lba: u64 = std::env::args().nth(2).unwrap().parse().unwrap();
    let mut img = Image::open(&path).unwrap();
    let mut buf = [0u8; 2048];
    img.read_sector(lba, &mut buf).unwrap();
    for (i, ch) in buf[..128].chunks(16).enumerate() {
        let hex: String = ch.iter().map(|b| format!("{:02x} ", b)).collect();
        println!("{:04x}: {}", i * 16, hex);
    }
}
