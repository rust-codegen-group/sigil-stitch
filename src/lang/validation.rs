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

/// Collect validation errors from an external hook without exposing existing
/// errors to clearing or mutation.
pub(crate) fn append_isolated(
    errors: &mut Vec<SigilStitchError>,
    collect: impl FnOnce(&mut Vec<SigilStitchError>),
) {
    let mut hook_errors = Vec::new();
    collect(&mut hook_errors);
    errors.extend(hook_errors);
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::{append_isolated, first_error};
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
            errors.push(
                crate::error::TypeDeclarationError::InvalidEnum {
                    type_name: "Demo".to_string(),
                    reason: "first".to_string(),
                }
                .into(),
            );
            errors.push(
                crate::error::TypeDeclarationError::InvalidEnum {
                    type_name: "Demo".to_string(),
                    reason: "second".to_string(),
                }
                .into(),
            );
        })
        .unwrap_err();

        assert_eq!(calls.get(), 1);
        assert!(err.to_string().contains("first"), "got: {err}");
    }

    #[test]
    fn append_isolated_preserves_existing_errors_and_appends_new_ones() {
        let mut errors = vec![SigilStitchError::TypeDeclaration {
            source: crate::error::TypeDeclarationError::InvalidEnum {
                type_name: "Demo".to_string(),
                reason: "existing".to_string(),
            },
        }];

        append_isolated(&mut errors, |hook_errors| {
            hook_errors.clear();
            hook_errors.push(
                crate::error::TypeDeclarationError::InvalidEnum {
                    type_name: "Demo".to_string(),
                    reason: "appended".to_string(),
                }
                .into(),
            );
        });

        assert_eq!(errors.len(), 2);
        assert!(errors[0].to_string().contains("existing"));
        assert!(errors[1].to_string().contains("appended"));
    }
}
