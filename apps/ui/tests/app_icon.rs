//! The app icon embedded in `precept-desktop.exe` (build.rs): the resource
//! file built from `assets/precept.ico` holds every image as an `RT_ICON` and
//! one group with id 1 naming them, as MSVC's linker expects.
#[path = "../icon_res.rs"]
mod icon_res;

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

#[test]
fn the_app_icon_becomes_icon_group_one_with_every_drawn_size() {
    let ico = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/precept.ico")).unwrap();
    let count = u16_at(&ico, 4) as usize;
    let sizes: Vec<u32> = (0..count)
        .map(|i| match ico[6 + 16 * i] {
            0 => 256,
            side => side as u32,
        })
        .collect();
    assert_eq!(sizes, [16, 20, 24, 32, 40, 48, 64, 256]);
    let res = icon_res::res_from_ico(&ico).unwrap();
    // Walk the resources: (type, name, data).
    let mut at = 0;
    let mut found = Vec::new();
    while at < res.len() {
        let size = u32_at(&res, at) as usize;
        assert_eq!(u32_at(&res, at + 4), 32, "header size");
        assert_eq!(u16_at(&res, at + 8), 0xFFFF);
        assert_eq!(u16_at(&res, at + 12), 0xFFFF);
        let data = &res[at + 32..at + 32 + size];
        found.push((u16_at(&res, at + 10), u16_at(&res, at + 14), data.to_vec()));
        at += 32 + size;
        at += (4 - at % 4) % 4;
    }
    assert_eq!(at, res.len());
    assert_eq!(
        (found[0].0, found[0].1, found[0].2.len()),
        (0, 0, 0),
        "leading empty resource"
    );
    let icons: Vec<_> = found.iter().filter(|r| r.0 == icon_res::RT_ICON).collect();
    assert_eq!(icons.len(), count);
    for (i, icon) in icons.iter().enumerate() {
        assert_eq!(icon.1 as usize, i + 1);
        assert!(
            icon.2.starts_with(b"\x89PNG"),
            "image {i} is the PNG as drawn"
        );
    }
    let groups: Vec<_> = found
        .iter()
        .filter(|r| r.0 == icon_res::RT_GROUP_ICON)
        .collect();
    assert_eq!(groups.len(), 1);
    let (_, name, group) = groups[0];
    assert_eq!(*name, 1, "the window class loads icon 1");
    assert_eq!((u16_at(group, 2), u16_at(group, 4) as usize), (1, count));
    for i in 0..count {
        let e = 6 + 14 * i;
        assert_eq!(&group[e..e + 12], &ico[6 + 16 * i..6 + 16 * i + 12]);
        assert_eq!(u32_at(group, e + 8) as usize, icons[i].2.len());
        assert_eq!(u16_at(group, e + 12) as usize, i + 1);
    }
    // Anything else is refused, not embedded.
    assert!(icon_res::res_from_ico(b"not an icon").is_err());
    assert!(icon_res::res_from_ico(&ico[..40]).is_err());
}
