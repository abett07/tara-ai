//! Validates supplied RGBA frame metadata; no capture, decode, or allocation.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameMeta {
    pub width: u32,
    pub height: u32,
    pub rgba_bytes: usize,
    pub sequence: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    InvalidDimensions,
    InvalidByteLength,
    InvalidSequence,
    StaleSequence,
}

/// A frame is fresh only if its positive sequence exceeds the previous sequence.
pub fn validate_frame(frame: FrameMeta, previous_sequence: Option<u64>) -> Result<(), FrameError> {
    if !(1..=1920).contains(&frame.width) || !(1..=1080).contains(&frame.height) {
        return Err(FrameError::InvalidDimensions);
    }
    let bytes = (frame.width as usize)
        .checked_mul(frame.height as usize)
        .and_then(|size| size.checked_mul(4))
        .ok_or(FrameError::InvalidByteLength)?;
    if frame.rgba_bytes != bytes {
        return Err(FrameError::InvalidByteLength);
    }
    if frame.sequence == 0 {
        return Err(FrameError::InvalidSequence);
    }
    if previous_sequence.is_some_and(|old| frame.sequence <= old) {
        return Err(FrameError::StaleSequence);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const FRAME: FrameMeta = FrameMeta {
        width: 1920,
        height: 1080,
        rgba_bytes: 8_294_400,
        sequence: 7,
    };

    #[test]
    fn checks_frame_dimensions_and_exact_byte_length() {
        assert_eq!(validate_frame(FRAME, None), Ok(()));
        assert_eq!(
            validate_frame(
                FrameMeta {
                    width: 1,
                    height: 1,
                    rgba_bytes: 4,
                    ..FRAME
                },
                None
            ),
            Ok(())
        );
        for (width, height) in [(0, 1080), (1, 0), (1921, 1), (1, u32::MAX)] {
            assert_eq!(
                validate_frame(
                    FrameMeta {
                        width,
                        height,
                        ..FRAME
                    },
                    None
                ),
                Err(FrameError::InvalidDimensions)
            );
        }
        assert_eq!(
            validate_frame(
                FrameMeta {
                    rgba_bytes: FRAME.rgba_bytes + 1,
                    ..FRAME
                },
                None
            ),
            Err(FrameError::InvalidByteLength)
        );
    }

    #[test]
    fn enforces_positive_strictly_increasing_sequence() {
        assert_eq!(
            validate_frame(
                FrameMeta {
                    sequence: 0,
                    ..FRAME
                },
                None
            ),
            Err(FrameError::InvalidSequence)
        );
        assert_eq!(validate_frame(FRAME, Some(6)), Ok(()));
        assert_eq!(
            validate_frame(FRAME, Some(7)),
            Err(FrameError::StaleSequence)
        );
        assert_eq!(
            validate_frame(FRAME, Some(u64::MAX)),
            Err(FrameError::StaleSequence)
        );
    }
}
