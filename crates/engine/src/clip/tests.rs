use std::path::PathBuf;

use super::parse::{self, Source};
use super::{Clip, Forms, Pasted, pick};

/// Windows' "HTML Format" around `fragment`, its offsets counted as a browser writes them.
fn cf_html(fragment: &str) -> String {
    let head = |a: usize, b: usize, c: usize, d: usize| {
        format!(
            "Version:0.9\r\nStartHTML:{a:010}\r\nEndHTML:{b:010}\r\nStartFragment:{c:010}\r\nEndFragment:{d:010}\r\n"
        )
    };
    let len = head(0, 0, 0, 0).len();
    let before = "<html>\r\n<body>\r\n<!--StartFragment-->";
    let after = "<!--EndFragment-->\r\n</body>\r\n</html>";
    let start = len + before.len();
    let end = start + fragment.len();
    format!(
        "{}{before}{fragment}{after}",
        head(len, end + after.len(), start, end)
    )
}

fn png_of(pic: &image::DynamicImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    pic.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn a_copied_bitmap_becomes_a_png_of_the_same_pixels() {
    let pic = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(3, 2, |x, y| {
        image::Rgb([x as u8 * 80, y as u8 * 120, 7])
    }));
    let mut bmp = std::io::Cursor::new(Vec::new());
    pic.write_to(&mut bmp, image::ImageFormat::Bmp).unwrap();
    // The clipboard holds a bitmap without its file header.
    let dib = bmp.into_inner()[14..].to_vec();
    let clips = pick(Forms {
        dib: Some(dib.clone()),
        ..Forms::default()
    });
    assert_eq!(clips, Pasted::Join(vec![Clip::Bitmap(dib.clone())]));
    let png = parse::dib_to_png(&dib).unwrap();
    let back = image::load_from_memory(&png).unwrap();
    assert_eq!(back.to_rgb8(), pic.to_rgb8());
    // A 32-bit bitmap whose alpha is zero everywhere is an opaque picture.
    let clear = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        2,
        2,
        image::Rgba([9, 8, 7, 0]),
    ));
    let mut bmp = std::io::Cursor::new(Vec::new());
    clear.write_to(&mut bmp, image::ImageFormat::Bmp).unwrap();
    let back =
        image::load_from_memory(&parse::dib_to_png(&bmp.into_inner()[14..]).unwrap()).unwrap();
    assert_eq!(
        back.to_rgba8().get_pixel(1, 1),
        &image::Rgba([9, 8, 7, 255])
    );
    // An encoded image beside it is taken as it is.
    let png = png_of(&pic);
    let clips = pick(Forms {
        image: Some(("png", png.clone())),
        dib: Some(vec![0; 64]),
        ..Forms::default()
    });
    assert_eq!(
        clips,
        Pasted::Join(vec![Clip::Image {
            name: "image.png".into(),
            bytes: png
        }])
    );
}

#[test]
fn a_copied_page_gives_its_image_or_its_address_and_words_stay_words() {
    let pixel = png_of(&image::DynamicImage::new_rgb8(1, 1));
    let data = format!(
        "data:image/png;base64,{}",
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &pixel)
    );
    // "Copy image" of an image whose address is a data URL: the image itself.
    let inside = cf_html(&format!("<img alt=\"x\" src=\"{data}\">"));
    assert_eq!(
        parse::html_images(&inside),
        vec![Source::Data {
            ext: "png",
            bytes: pixel.clone()
        }]
    );
    // An image on the web: its address, its entities read; `data-src` and `srcset` are not it.
    let web = cf_html(
        "<img data-src=\"https://x/lazy.png\" srcset=\"https://x/s.png 2x\" src='https://cdn.example/a.png?w=1&amp;h=2' />",
    );
    let clips = pick(Forms {
        html: Some(web),
        ..Forms::default()
    });
    assert_eq!(
        clips,
        Pasted::Join(vec![Clip::Url("https://cdn.example/a.png?w=1&h=2".into())])
    );
    // A paragraph with an image in it is pasted as words.
    let words = cf_html("<p>See this <img src=\"https://x/a.png\"> chart</p>");
    let clips = pick(Forms {
        html: Some(words),
        text: Some("See this  chart".into()),
        ..Forms::default()
    });
    assert_eq!(clips, Pasted::Text("See this  chart".into()));
    // A data URL copied as text is an image; any other text is not.
    let clips = pick(Forms {
        text: Some(format!("  {data}\n")),
        ..Forms::default()
    });
    assert!(
        matches!(&clips, Pasted::Join(c) if matches!(&c[..], [Clip::Image { bytes, .. }] if *bytes == pixel))
    );
    assert_eq!(
        pick(Forms {
            text: Some("data: not an image".into()),
            ..Forms::default()
        }),
        Pasted::Text("data: not an image".into())
    );
}

/// A spreadsheet's range, or a slide's text, comes with a picture of it: the words are pasted,
/// never the picture. A picture with an address alone beside it gives the picture.
#[test]
fn words_come_before_the_picture_a_program_adds() {
    let cells = "Name\tTotal\r\nA\t12\r\n";
    let range = pick(Forms {
        dib: Some(vec![0; 64]),
        html: Some(cf_html(
            "<table><tr><td>Name</td><td>Total</td></tr></table>",
        )),
        text: Some(cells.into()),
        ..Forms::default()
    });
    assert_eq!(range, Pasted::Text(cells.into()));
    let shot = pick(Forms {
        dib: Some(vec![0; 64]),
        text: Some("https://example.com/a.png".into()),
        ..Forms::default()
    });
    assert_eq!(shot, Pasted::Join(vec![Clip::Bitmap(vec![0; 64])]));
    // A page that is an image alone, its caption copied with it: the image.
    let figure = pick(Forms {
        html: Some(cf_html("<img src=\"https://x/a.png\" alt=\"chart\">")),
        text: Some("chart".into()),
        ..Forms::default()
    });
    assert_eq!(
        figure,
        Pasted::Join(vec![Clip::Url("https://x/a.png".into())])
    );
    assert_eq!(pick(Forms::default()), Pasted::Nothing);
}

#[test]
fn files_copied_in_a_file_manager_come_first() {
    let files = vec![
        PathBuf::from(r"C:\Users\me\a b.png"),
        PathBuf::from(r"C:\x.pdf"),
    ];
    let clips = pick(Forms {
        files: files.clone(),
        text: Some("ignored".into()),
        ..Forms::default()
    });
    assert_eq!(clips, Pasted::Join(vec![Clip::Files(files)]));
}

#[test]
fn pasted_paths_become_files_and_any_other_text_stays_text() {
    let known = [
        r"C:\Users\me\My shots\a.png",
        r"C:\x.pdf",
        "/home/me/My shot.png",
        "/tmp/b.txt",
        "Cargo.toml",
    ];
    let is_file = |p: &std::path::Path| known.iter().any(|k| std::path::Path::new(k) == p);
    let paths = |t: &str| parse::pasted_paths(t, is_file);
    let all = |v: &[&str]| Some(v.iter().map(PathBuf::from).collect::<Vec<_>>());
    // A drop in a terminal: quoted, one or several, as the system writes paths (a drive path is
    // no path outside Windows; there a terminal may also escape a space with a backslash).
    assert_eq!(
        paths("'/home/me/My shot.png' /tmp/b.txt"),
        all(&["/home/me/My shot.png", "/tmp/b.txt"])
    );
    #[cfg(windows)]
    assert_eq!(
        paths(r#""C:\Users\me\My shots\a.png" C:\x.pdf"#),
        all(&[r"C:\Users\me\My shots\a.png", r"C:\x.pdf"])
    );
    #[cfg(not(windows))]
    assert_eq!(
        paths(r"/home/me/My\ shot.png /tmp/b.txt"),
        all(&["/home/me/My shot.png", "/tmp/b.txt"])
    );
    // A path with spaces pasted as it is, and one per line.
    assert_eq!(
        paths("  /home/me/My shot.png \n"),
        all(&["/home/me/My shot.png"])
    );
    assert_eq!(
        paths("/tmp/b.txt\r\n/home/me/My shot.png"),
        all(&["/tmp/b.txt", "/home/me/My shot.png"])
    );
    // A file manager's address.
    assert_eq!(
        paths("file:///home/me/My%20shot.png"),
        all(&["/home/me/My shot.png"])
    );
    // Words, or a path among words: text.
    assert_eq!(paths("look at C:\\x.pdf"), None);
    assert_eq!(paths("hello"), None);
    assert_eq!(paths(""), None);
    // A name alone is words, even where the terminal's folder holds that file.
    assert_eq!(paths("Cargo.toml"), None);
}
