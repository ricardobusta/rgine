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

/// Convert positions reported in screen coordinates to a window-local content
/// rectangle before applying the same bounds checks as platform content rects.
#[cfg(any(target_os = "ios", test))]
pub(crate) fn positioned_content_insets(
    full_size: [u32; 2],
    outer_origin: [i32; 2],
    content_origin: [i32; 2],
    content_size: [u32; 2],
) -> [u32; 4] {
    let left = i64::from(content_origin[0]) - i64::from(outer_origin[0]);
    let top = i64::from(content_origin[1]) - i64::from(outer_origin[1]);
    let right = left + i64::from(content_size[0]);
    let bottom = top + i64::from(content_size[1]);
    let (Ok(left), Ok(top), Ok(right), Ok(bottom)) = (
        i32::try_from(left),
        i32::try_from(top),
        i32::try_from(right),
        i32::try_from(bottom),
    ) else {
        return [0; 4];
    };
    content_insets(full_size[0], full_size[1], left, top, right, bottom)
}

#[cfg(test)]
mod tests {
    use super::{content_insets, positioned_content_insets};

    #[test]
    fn content_rect_tracks_rotation_and_rejects_unusable_geometry() {
        assert_eq!(content_insets(400, 800, 0, 48, 400, 776), [48, 0, 24, 0]);
        assert_eq!(content_insets(800, 400, 32, 0, 768, 400), [0, 32, 0, 32]);
        assert_eq!(content_insets(400, 800, -1, 0, 400, 800), [0; 4]);
        assert_eq!(content_insets(400, 800, 0, 0, 401, 800), [0; 4]);
        assert_eq!(content_insets(400, 800, 0, 800, 400, 800), [0; 4]);
    }

    #[test]
    fn positioned_content_rect_rejects_invalid_window_geometry() {
        assert_eq!(
            positioned_content_insets([400, 800], [10, 20], [10, 68], [400, 728]),
            [48, 0, 24, 0]
        );
        assert_eq!(
            positioned_content_insets([800, 400], [10, 20], [42, 20], [736, 400]),
            [0, 32, 0, 32]
        );
        assert_eq!(
            positioned_content_insets([400, 800], [10, 20], [9, 68], [400, 728]),
            [0; 4]
        );
        assert_eq!(
            positioned_content_insets([400, 800], [10, 20], [10, 68], [401, 728]),
            [0; 4]
        );
        assert_eq!(
            positioned_content_insets([400, 800], [0, 0], [i32::MAX, 0], [400, 800]),
            [0; 4]
        );
    }
}
