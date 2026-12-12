//! Validates widget metadata only. Does not resolve sources or render widgets.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetKind {
    Table,
    Metric,
    Bar,
    Tracker,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetSize {
    S,
    M,
    L,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidgetMetadata<'a> {
    pub id: i64,
    pub title: &'a str,
    pub kind: WidgetKind,
    pub size: WidgetSize,
    pub source_id: Option<i64>,
    pub source_revision: Option<i64>,
}

pub fn validate_widget(widget: &WidgetMetadata<'_>) -> Result<(), &'static str> {
    if widget.id <= 0 {
        return Err("widget ID must be positive");
    }
    if widget.title.len() > 80
        || widget.title.trim().is_empty()
        || widget.title.chars().any(char::is_control)
    {
        return Err("title must be bounded and printable");
    }
    match (widget.source_id, widget.source_revision) {
        (None, None) => Ok(()),
        (Some(id), Some(revision)) if id > 0 && revision > 0 => Ok(()),
        _ => Err("source ID and revision must both be present and positive, or both absent"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const WIDGET: WidgetMetadata<'_> = WidgetMetadata {
        id: 1,
        title: " Project tracker ",
        kind: WidgetKind::Tracker,
        size: WidgetSize::M,
        source_id: Some(3),
        source_revision: Some(5),
    };

    #[test]
    fn permits_pinned_source_or_no_source() {
        assert_eq!(validate_widget(&WIDGET), Ok(()));
        assert_eq!(
            validate_widget(&WidgetMetadata {
                source_id: None,
                source_revision: None,
                ..WIDGET
            }),
            Ok(())
        );
        for (source_id, source_revision) in [
            (None, Some(5)),
            (Some(1), None),
            (Some(0), Some(1)),
            (Some(1), Some(-1)),
        ] {
            assert!(
                validate_widget(&WidgetMetadata {
                    source_id,
                    source_revision,
                    ..WIDGET
                })
                .is_err()
            );
        }
    }

    #[test]
    fn rejects_invalid_id_and_title() {
        assert!(validate_widget(&WidgetMetadata { id: 0, ..WIDGET }).is_err());
        assert!(
            validate_widget(&WidgetMetadata {
                title: &"é".repeat(40),
                ..WIDGET
            })
            .is_ok()
        );
        for title in ["", " ", "Title\n", &"é".repeat(41)] {
            assert!(validate_widget(&WidgetMetadata { title, ..WIDGET }).is_err());
        }
    }
}
