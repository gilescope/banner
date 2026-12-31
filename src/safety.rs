pub(crate) fn allocation_size(width: usize, height: usize) -> Option<usize> {
    width.checked_mul(height)?.checked_mul(4)
}

pub(crate) fn copy_exact(dst: &mut [u8], src: &[u8], n: usize) -> Result<(), ()> {
    match (dst.get_mut(..n), src.get(..n)) {
        (Some(dst), Some(src)) => {
            dst.copy_from_slice(src);
            Ok(())
        }
        _ => Err(()),
    }
}

#[cfg(test)]
mod tests {
    use super::{allocation_size, copy_exact};

    #[test]
    fn allocation_size_checks_multiplication() {
        assert_eq!(allocation_size(2, 3), Some(24));
        assert_eq!(allocation_size(usize::MAX, 2), None);
    }

    #[test]
    fn copy_exact_rejects_short_buffers() {
        let mut dst = [0u8; 2];
        assert!(copy_exact(&mut dst, b"abc", 3).is_err());
        assert_eq!(dst, [0, 0]);
        assert!(copy_exact(&mut dst, b"ab", 3).is_err());
    }

    #[test]
    fn copy_exact_copies_requested_prefix() {
        let mut dst = [0u8; 4];
        assert_eq!(copy_exact(&mut dst, b"abcd", 2), Ok(()));
        assert_eq!(dst, [b'a', b'b', 0, 0]);
    }
}
