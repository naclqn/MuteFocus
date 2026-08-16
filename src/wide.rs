/// UTF-8 を NUL 終端 UTF-16 にする。Win32 の `*const u16` 向け。
pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::to_wide_null;

    #[test]
    fn terminates_with_null() {
        let wide = to_wide_null("ab");
        assert_eq!(wide, vec![b'a' as u16, b'b' as u16, 0]);
    }
}
