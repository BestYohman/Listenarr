//! The fields of the forms. Each has its name in front and its help below, which a screen reader says too.

use maud::{Markup, html};

/// A name that only differs by its value, such as for the fields of a list.
fn help_id(name: &str, help: &str) -> Option<String> {
    (!help.is_empty()).then(|| format!("{name}-help"))
}

fn row(name: &str, label: &str, help: &str, field: &Markup) -> Markup {
    html! {
        div.field {
            label for=(name) { (label) }
            div {
                (field)
                @if let Some(id) = help_id(name, help) { p.help id=(id) { (help) } }
            }
        }
    }
}

pub fn text(name: &str, label: &str, value: &str, help: &str) -> Markup {
    row(
        name,
        label,
        help,
        &html! {
            input id=(name) name=(name) value=(value) aria-describedby=[help_id(name, help)] spellcheck="false" autocomplete="off";
        },
    )
}

/// A folder, with a button to look for it.
pub fn folder(name: &str, label: &str, value: &str, help: &str) -> Markup {
    row(
        name,
        label,
        help,
        &html! {
            div.browse data-browse=(name) {
                input id=(name) name=(name) value=(value) aria-describedby=[help_id(name, help)] spellcheck="false" autocomplete="off";
            }
        },
    )
}

/// Never shows what is saved: an empty field keeps it.
pub fn secret(name: &str, label: &str, has_one: bool, help: &str) -> Markup {
    row(
        name,
        label,
        help,
        &html! {
            input type="password" id=(name) name=(name) aria-describedby=[help_id(name, help)] autocomplete="new-password"
                placeholder=[has_one.then_some("Saved. Leave empty to keep it.")];
        },
    )
}

pub fn number(name: &str, label: &str, value: i64, help: &str) -> Markup {
    row(
        name,
        label,
        help,
        &html! {
            input type="number" id=(name) name=(name) value=(value) aria-describedby=[help_id(name, help)];
        },
    )
}

pub fn area(name: &str, label: &str, value: &str, help: &str) -> Markup {
    row(
        name,
        label,
        help,
        &html! {
            textarea id=(name) name=(name) rows="4" aria-describedby=[help_id(name, help)] { (value) }
        },
    )
}

pub fn select<'a>(
    name: &str,
    label: &str,
    value: &str,
    all: impl IntoIterator<Item = (&'a str, &'a str)>,
    help: &str,
) -> Markup {
    row(
        name,
        label,
        help,
        &html! {
            select id=(name) name=(name) aria-describedby=[help_id(name, help)] {
                @for (item, shown) in all { option value=(item) selected[item == value] { (shown) } }
            }
        },
    )
}

pub fn tick(name: &str, label: &str, is_ticked: bool, help: &str) -> Markup {
    html! {
        div.field.ticked {
            span {}
            div {
                label.tick {
                    input type="checkbox" name=(name) checked[is_ticked] aria-describedby=[help_id(name, help)];
                    span { (label) }
                }
                @if let Some(id) = help_id(name, help) { p.help id=(id) { (help) } }
            }
        }
    }
}

pub fn problem(problem: Option<&str>) -> Markup {
    html! { @if let Some(problem) = problem { p.problem role="alert" { (problem) } } }
}

/// The buttons under a form. `delete` asks first, with these words.
pub fn buttons(back: &str, test: bool, delete: Option<&str>) -> Markup {
    html! {
        div.buttons {
            button.button.primary name="do" value="save" { "Save" }
            @if test { button.button name="do" value="test" { "Test" } }
            a.button href=(back) { "Cancel" }
            @if let Some(question) = delete {
                button.button.danger name="do" value="delete" data-ask=(question) formnovalidate { "Delete" }
            }
        }
    }
}

/// A button that does one thing at once.
pub fn action(to: &str, label: &str, fields: &[(&str, &str)], question: Option<&str>) -> Markup {
    html! {
        form.action method="post" action=(to) {
            @for (name, value) in fields { input type="hidden" name=(name) value=(value); }
            button.button data-ask=[question] { (label) }
        }
    }
}
