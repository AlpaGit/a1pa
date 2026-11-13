use super::*;

/// A square PNG's first bytes, `side` pixels a side (its header is all `read` looks at).
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    b.extend_from_slice(&width.to_be_bytes());
    b.extend_from_slice(&height.to_be_bytes());
    b.extend_from_slice(&[8, 6, 0, 0, 0]);
    b
}

/// An icon reads by what its bytes are, square only, an ICO by its largest PNG frame; an
/// initial is the name's first letter or digit, in capitals.
#[test]
fn an_icon_reads_by_its_bytes_and_a_name_gives_its_initial() {
    assert_eq!(
        read(&png(32, 32), true).map(|i| i.format),
        Some(Format::Png)
    );
    assert_eq!(read(&png(64, 32), true), None, "a found icon is square");
    assert!(
        read(&png(64, 32), false).is_some(),
        "a picked one may be any shape"
    );
    assert_eq!(
        read(b"<?xml version=\"1.0\"?><svg viewBox=\"0 0 1 1\"/>", true).map(|i| i.format),
        Some(Format::Svg)
    );
    assert_eq!(read(b"plain text", true), None);
    // An ICO of two frames: a small PNG and a larger one, the larger taken.
    let (small, large) = (png(16, 16), png(48, 48));
    let mut ico = vec![0, 0, 1, 0, 2, 0];
    let first = 6 + 2 * 16;
    for (side, frame, at) in [(16u8, &small, first), (48u8, &large, first + small.len())] {
        ico.extend_from_slice(&[side, side, 0, 0, 1, 0, 32, 0]);
        ico.extend_from_slice(&(frame.len() as u32).to_le_bytes());
        ico.extend_from_slice(&(at as u32).to_le_bytes());
    }
    ico.extend_from_slice(&small);
    ico.extend_from_slice(&large);
    assert_eq!(
        read(&ico, true).map(|i| i.bytes.to_vec()),
        Some(large.clone())
    );
    assert_eq!(initial("boutique"), "B");
    assert_eq!(initial("_api"), "A");
    assert_eq!(initial("élan"), "É");
    assert_eq!(initial("--"), "-");
}

/// A picked raster is kept made small, its longest side 64 px and its shape kept, a JPEG still a
/// JPEG; an icon already that small and an SVG are kept as they are; a large SVG is refused.
#[test]
fn a_picked_icon_is_kept_small() {
    let encoded = |w: u32, h: u32, f: image::ImageFormat| {
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::new(w, h))
            .write_to(&mut out, f)
            .unwrap();
        out.into_inner()
    };
    let size = |b: &[u8]| {
        let pic = image::load_from_memory(b).unwrap();
        (pic.width(), pic.height())
    };
    let wide = encoded(512, 256, image::ImageFormat::Png);
    let wide = kept_bytes(&wide).unwrap();
    assert_eq!(read(&wide, false).unwrap().format, Format::Png);
    assert_eq!(size(&wide), (64, 32));
    let photo = encoded(300, 600, image::ImageFormat::Jpeg);
    let photo = kept_bytes(&photo).unwrap();
    assert_eq!(read(&photo, false).unwrap().format, Format::Jpeg);
    assert_eq!(size(&photo), (32, 64));
    let small = encoded(48, 48, image::ImageFormat::Png);
    assert_eq!(kept_bytes(&small).unwrap().as_ref(), small.as_slice());
    let svg = b"<svg viewBox=\"0 0 1 1\"/>";
    assert_eq!(kept_bytes(svg).unwrap().as_ref(), svg.as_slice());
    let mut huge = b"<svg>".to_vec();
    huge.resize(MAX_PICKED_SVG as usize + 1, b' ');
    assert!(kept_bytes(&huge).is_err());
    assert!(kept_bytes(b"plain text").is_err());
}

/// A project's icon is found where projects keep theirs, the most telling name first: its usual
/// folders, then a monorepo's packages, then its own files; never in its builds, dependencies or
/// any other folder.
#[test]
fn a_projects_icon_is_found_where_it_usually_lies() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let put = |rel: &str| {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, png(16, 16)).unwrap();
    };
    put("node_modules/pkg/favicon.svg");
    put("docs/site/favicon.png");
    assert_eq!(
        find(root),
        None,
        "dependencies and other folders are not looked into"
    );
    put("logo.png");
    assert_eq!(find(root), Some(root.join("logo.png")));
    put("packages/web/public/icon.png");
    assert_eq!(
        find(root),
        Some(root.join("packages/web/public/icon.png")),
        "a package's before the root's own files"
    );
    put("public/img/icon-192.png");
    assert_eq!(find(root), Some(root.join("public/img/icon-192.png")));
    put("public/favicon.png");
    assert_eq!(find(root), Some(root.join("public/favicon.png")));
}
