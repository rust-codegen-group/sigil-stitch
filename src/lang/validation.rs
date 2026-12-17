//! Shared crate-internal validation helpers for language adapters.

use crate::error::SigilStitchError;

/// Run an error-collecting validation pass and return its first error, if any.
pub(crate) fn first_error(
    collect: impl FnOnce(&mut Vec<SigilStitchError>),
) -> Result<(), SigilStitchError> {
    let mut errors = Vec::new();
    collect(&mut errors);
    match errors.into_iter().next() {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::first_error;
    use crate::error::SigilStitchError;

    #[test]
    fn empty_collector_returns_ok_and_runs_once() {
        let calls = Cell::new(0);
        let result = first_error(|_| calls.set(calls.get() + 1));

        assert!(result.is_ok());
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn returns_first_collected_error_in_order() {
        let calls = Cell::new(0);
        let err = first_error(|errors| {
            calls.set(calls.get() + 1);
            errors.push(SigilStitchError::InvalidEnum {
                type_name: "Demo".to_string(),
                reason: "first".to_string(),
            });
            errors.push(SigilStitchError::InvalidEnum {
                type_name: "Demo".to_string(),
                reason: "second".to_string(),
            });
        })
        .unwrap_err();

        assert_eq!(calls.get(), 1);
        assert!(err.to_string().contains("first"), "got: {err}");
    }
}
