/// Convert a window-local content rectangle into top, right, bottom and left insets.
pub(crate) fn content_insets(
    width: u32,
    height: u32,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
) -> [u32; 4] {
    let (Ok(left), Ok(top), Ok(right), Ok(bottom)) = (
        u32::try_from(left),
        u32::try_from(top),
        u32::try_from(right),
        u32::try_from(bottom),
    ) else {
        return [0; 4];
    };
    if right > width || bottom > height || left >= right || top >= bottom {
        return [0; 4];
    }
    [top, width - right, height - bottom, left]
}

#[cfg(test)]
mod tests {
    use super::content_insets;

    #[test]
    fn content_rect_tracks_rotation_and_rejects_unusable_geometry() {
        assert_eq!(content_insets(400, 800, 0, 48, 400, 776), [48, 0, 24, 0]);
        assert_eq!(content_insets(800, 400, 32, 0, 768, 400), [0, 32, 0, 32]);
        assert_eq!(content_insets(400, 800, -1, 0, 400, 800), [0; 4]);
        assert_eq!(content_insets(400, 800, 0, 0, 401, 800), [0; 4]);
        assert_eq!(content_insets(400, 800, 0, 800, 400, 800), [0; 4]);
    }
}
