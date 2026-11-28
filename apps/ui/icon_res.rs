//! The app icon as a Windows resource file (`.res`): every image of an
//! `.ico` as an `RT_ICON`, and one `RT_GROUP_ICON` with id 1, the icon the
//! window class, Explorer and the taskbar load. MSVC's linker takes a `.res`
//! as an input, so no resource compiler is needed.

/// The `.res` for `ico`, or why `ico` is not an icon file.
pub fn res_from_ico(ico: &[u8]) -> Result<Vec<u8>, &'static str> {
    let u16_at = |at: usize| -> Result<u16, &'static str> {
        ico.get(at..at + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .ok_or("truncated icon")
    };
    let u32_at = |at: usize| -> Result<u32, &'static str> {
        ico.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or("truncated icon")
    };
    if u16_at(0)? != 0 || u16_at(2)? != 1 {
        return Err("not an icon file");
    }
    let count = u16_at(4)?;
    if count == 0 || count > 64 {
        return Err("no icon images");
    }
    let mut res = Vec::new();
    // A .res starts with an empty resource.
    entry(&mut res, 0, 0, 0, &[]);
    let mut group = Vec::new();
    group.extend_from_slice(&0u16.to_le_bytes());
    group.extend_from_slice(&1u16.to_le_bytes());
    group.extend_from_slice(&count.to_le_bytes());
    for index in 0..count {
        let at = 6 + 16 * index as usize;
        let header = ico.get(at..at + 12).ok_or("truncated icon")?;
        let size = u32_at(at + 8)? as usize;
        let offset = u32_at(at + 12)? as usize;
        let image = ico
            .get(offset..offset.checked_add(size).ok_or("bad image size")?)
            .ok_or("truncated image")?;
        let id = index + 1;
        entry(&mut res, RT_ICON, id, 0x1010, image);
        // GRPICONDIRENTRY: the ICONDIRENTRY's first 12 bytes, then the id.
        group.extend_from_slice(header);
        group.extend_from_slice(&id.to_le_bytes());
    }
    entry(&mut res, RT_GROUP_ICON, 1, 0x1030, &group);
    Ok(res)
}

pub const RT_ICON: u16 = 3;
pub const RT_GROUP_ICON: u16 = 14;

/// One resource: its 32-byte header (numeric type and name), the data, and
/// padding to a 4-byte boundary.
fn entry(res: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
    res.extend_from_slice(&(data.len() as u32).to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes());
    res.extend_from_slice(&0xFFFFu16.to_le_bytes());
    res.extend_from_slice(&kind.to_le_bytes());
    res.extend_from_slice(&0xFFFFu16.to_le_bytes());
    res.extend_from_slice(&name.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    res.extend_from_slice(&flags.to_le_bytes()); // MemoryFlags
    res.extend_from_slice(&0x0409u16.to_le_bytes()); // LanguageId: en-US
    res.extend_from_slice(&0u32.to_le_bytes()); // Version
    res.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    res.extend_from_slice(data);
    while !res.len().is_multiple_of(4) {
        res.push(0);
    }
}
