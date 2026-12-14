//! 生成测试用图片（无需外部图形库）：
//! `cargo run --release --example make_test_image -- out.png 800 4200`
//!
//! 白底 + 若干灰黑条模拟文本行，用于验证超长图切页与版面识别，不追求可读性。

use image::{GrayImage, Luma};

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().unwrap_or_else(|| "long.png".into());
    let width: u32 = args.next().and_then(|v| v.parse().ok()).unwrap_or(800);
    let height: u32 = args.next().and_then(|v| v.parse().ok()).unwrap_or(4200);

    let mut image = GrayImage::from_pixel(width, height, Luma([255]));
    let margin = (width / 20).max(8);
    let mut y = margin;
    let mut line = 0;
    while y + 14 < height {
        let line_height = 6 + (line % 3) * 3;
        for dy in 0..line_height {
            for x in margin..width.saturating_sub(margin) {
                image.put_pixel(x, y + dy as u32, Luma([40]));
            }
        }
        y += 40;
        line += 1;
    }
    image.save(&path).expect("写出图片失败");
    println!("generated {path} ({width}x{height})");
}
