use super::{Component, Param, Property, clean_name};

/// Writes components the way every program expects them: long lines folded, and
/// each ending in a return and a new line.
pub fn write(components: &[Component]) -> String {
    let mut out = String::new();
    for component in components {
        one(component, &mut out);
    }
    out
}

fn one(component: &Component, out: &mut String) {
    let name = one_line(&component.name);
    fold(&format!("BEGIN:{name}"), out);
    for property in &component.properties {
        fold(&line(property), out);
    }
    for inside in &component.components {
        one(inside, out);
    }
    fold(&format!("END:{name}"), out);
}

fn line(property: &Property) -> String {
    let mut out = String::new();
    if let Some(group) = &property.group {
        out.push_str(&clean_name(group));
        out.push('.');
    }
    out.push_str(&clean_name(&property.name));
    for param in &property.params {
        out.push(';');
        push_param(param, &mut out);
    }
    out.push(':');
    out.push_str(&one_line(&property.value));
    out
}

fn push_param(param: &Param, out: &mut String) {
    out.push_str(&clean_name(&param.name));
    for (i, value) in param.values.iter().enumerate() {
        out.push(if i == 0 { '=' } else { ',' });
        let quote = value.contains([':', ';', ',']);
        if quote {
            out.push('"');
        }
        for c in value.chars() {
            match c {
                '\n' => out.push_str("^n"),
                '"' => out.push_str("^'"),
                '^' => out.push_str("^^"),
                c if c.is_control() => {}
                c => out.push(c),
            }
        }
        if quote {
            out.push('"');
        }
    }
}

/// A line break in a value would start a new property, which is how somebody's
/// text could add a guest to a meeting.
fn one_line(text: &str) -> String {
    text.chars().filter(|c| !matches!(c, '\r' | '\n')).collect()
}

/// Lines hold at most 75 bytes, and are never split inside a letter.
fn fold(line: &str, out: &mut String) {
    let mut used = 0;
    for c in line.chars() {
        if used + c.len_utf8() > 75 {
            out.push_str("\r\n ");
            used = 1;
        }
        out.push(c);
        used += c.len_utf8();
    }
    out.push_str("\r\n");
}
