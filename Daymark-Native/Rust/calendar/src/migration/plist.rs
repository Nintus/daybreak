//! Read the two dictionary levels of a binary Sources plist. Skip data blobs,
//! unrelated values and nested objects. The format never drives recursion.
use super::Discovery;
struct Plist<'a> {
    data: &'a [u8],
    offset_size: usize,
    ref_size: usize,
    count: usize,
    table: usize,
}
fn number(data: &[u8], at: usize, size: usize) -> Option<usize> {
    if !(1..=8).contains(&size) {
        return None;
    }
    let mut v = 0usize;
    for &b in data.get(at..at.checked_add(size)?)? {
        v = v.checked_mul(256)?.checked_add(b.into())?;
    }
    Some(v)
}
impl Plist<'_> {
    fn object(&self, id: usize) -> Option<(u8, usize, usize)> {
        if id >= self.count {
            return None;
        }
        let mut at = number(
            self.data,
            self.table + id * self.offset_size,
            self.offset_size,
        )?;
        if at < 8 || at >= self.table {
            return None;
        }
        let tag = self.data[at];
        at += 1;
        let mut len = usize::from(tag & 15);
        if len == 15 {
            let b = *self.data.get(at)?;
            at += 1;
            if !(0x10..=0x13).contains(&b) {
                return None;
            }
            let bytes = 1 << (b & 3);
            len = number(self.data, at, bytes)?;
            at += bytes;
        }
        if len > 100_000 || at > self.table {
            return None;
        }
        Some((tag >> 4, at, len))
    }
    fn dictionary(&self, id: usize) -> Option<Vec<(usize, usize)>> {
        let (ty, start, len) = self.object(id)?;
        if ty != 13 || len > 1000 || start + 2 * len * self.ref_size > self.table {
            return None;
        }
        let index = |n| number(self.data, start + n * self.ref_size, self.ref_size);
        (0..len)
            .map(|i| Some((index(i)?, index(i + len)?)))
            .collect()
    }
    fn text(&self, id: usize, limit: usize) -> Option<String> {
        let (ty, at, len) = self.object(id)?;
        if len > limit || !matches!(ty, 5 | 6) {
            return None;
        }
        let end = at + len * if ty == 6 { 2 } else { 1 };
        if end > self.table {
            return None;
        }
        let bytes = &self.data[at..end];
        if ty == 5 {
            return std::str::from_utf8(bytes).ok().map(str::to_owned);
        }
        String::from_utf16(
            &bytes
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_be_bytes)
                .collect::<Vec<_>>(),
        )
        .ok()
    }
}
pub(super) fn accounts(data: &[u8], out: &mut Discovery) -> Option<()> {
    if !(40..=4_000_000).contains(&data.len()) || !data.starts_with(b"bplist00") {
        return None;
    }
    let trailer = data.len() - 32;
    let offset_size = data[trailer + 6] as usize;
    let ref_size = data[trailer + 7] as usize;
    let count = number(data, trailer + 8, 8)?;
    let root = number(data, trailer + 16, 8)?;
    let table = number(data, trailer + 24, 8)?;
    if !(1..=8).contains(&offset_size)
        || !(1..=8).contains(&ref_size)
        || !(1..=100_000).contains(&count)
        || !(8..=trailer).contains(&table)
        || table + count * offset_size > trailer
    {
        return None;
    }
    let file = Plist {
        data,
        offset_size,
        ref_size,
        count,
        table,
    };
    let mut budget = 50_000usize;
    let mut visited = std::collections::HashSet::new();
    for (_, id) in file.dictionary(root)? {
        if id == root || !visited.insert(id) {
            continue;
        }
        let Some(fields) = file.dictionary(id) else {
            continue;
        };
        budget = budget.checked_sub(fields.len())?;
        let (mut email, mut user, mut url, mut kind): (String, String, String, String) =
            Default::default();
        for (k, v) in fields {
            match file.text(k, 40).as_deref() {
                Some("EmailAddress") => email = file.text(v, 320).unwrap_or_default(),
                Some("Username") => user = file.text(v, 320).unwrap_or_default(),
                Some("ServerURL") => url = file.text(v, 4096).unwrap_or_default(),
                Some("Type") => kind = file.text(v, 64).unwrap_or_default(),
                _ => {}
            }
        }
        out.add(
            "Fantastical",
            if email.is_empty() { &user } else { &email },
            &url,
            &kind,
        );
    }
    Some(())
}
