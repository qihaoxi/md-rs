/// Small terminal-oriented TeX simplifier. This is not a TeX engine: it maps
/// common commands to Unicode and unwraps simple fractions/roots.
pub fn format_math(source: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = source.trim().chars().collect();
    let mut index = 0usize;
    while index < chars.len() {
        if chars[index] != '\\' {
            push_super_sub(&mut out, &chars, &mut index);
            continue;
        }
        let Some((command, next)) = read_command(&chars, index) else {
            out.push(chars[index]);
            index += 1;
            continue;
        };
        match command.as_str() {
            "frac" => {
                if let Some((numerator, next)) = read_group(&chars, next) {
                    if let Some((denominator, rest)) = read_group(&chars, next) {
                        out.push_str(&format_math(&numerator));
                        out.push('⁄');
                        out.push_str(&format_math(&denominator));
                        index = rest;
                        continue;
                    }
                }
                out.push_str("\\frac");
                index = next;
            }
            "sqrt" => {
                if let Some((inner, rest)) = read_group(&chars, next) {
                    out.push('√');
                    out.push('(');
                    out.push_str(&format_math(&inner));
                    out.push(')');
                    index = rest;
                } else {
                    out.push('√');
                    index = next;
                }
            }
            "text" | "mathrm" | "mathbf" | "mathit" => {
                if let Some((inner, rest)) = read_group(&chars, next) {
                    out.push_str(&inner);
                    index = rest;
                } else {
                    index = next;
                }
            }
            "left" | "right" | "big" | "Big" | "bigl" | "bigr" => {
                index = next;
            }
            "alpha" => {
                out.push('α');
                index = next;
            }
            "beta" => {
                out.push('β');
                index = next;
            }
            "gamma" => {
                out.push('γ');
                index = next;
            }
            "delta" => {
                out.push('δ');
                index = next;
            }
            "epsilon" => {
                out.push('ε');
                index = next;
            }
            "zeta" => {
                out.push('ζ');
                index = next;
            }
            "eta" => {
                out.push('η');
                index = next;
            }
            "theta" => {
                out.push('θ');
                index = next;
            }
            "lambda" => {
                out.push('λ');
                index = next;
            }
            "mu" => {
                out.push('μ');
                index = next;
            }
            "nu" => {
                out.push('ν');
                index = next;
            }
            "xi" => {
                out.push('ξ');
                index = next;
            }
            "pi" => {
                out.push('π');
                index = next;
            }
            "rho" => {
                out.push('ρ');
                index = next;
            }
            "sigma" => {
                out.push('σ');
                index = next;
            }
            "tau" => {
                out.push('τ');
                index = next;
            }
            "phi" => {
                out.push('φ');
                index = next;
            }
            "chi" => {
                out.push('χ');
                index = next;
            }
            "psi" => {
                out.push('ψ');
                index = next;
            }
            "omega" => {
                out.push('ω');
                index = next;
            }
            "Gamma" => {
                out.push('Γ');
                index = next;
            }
            "Delta" => {
                out.push('Δ');
                index = next;
            }
            "Theta" => {
                out.push('Θ');
                index = next;
            }
            "Lambda" => {
                out.push('Λ');
                index = next;
            }
            "Pi" => {
                out.push('Π');
                index = next;
            }
            "Sigma" => {
                out.push('Σ');
                index = next;
            }
            "Phi" => {
                out.push('Φ');
                index = next;
            }
            "Psi" => {
                out.push('Ψ');
                index = next;
            }
            "Omega" => {
                out.push('Ω');
                index = next;
            }
            "sum" => {
                out.push('∑');
                index = next;
            }
            "prod" => {
                out.push('∏');
                index = next;
            }
            "int" => {
                out.push('∫');
                index = next;
            }
            "infty" => {
                out.push('∞');
                index = next;
            }
            "pm" => {
                out.push('±');
                index = next;
            }
            "mp" => {
                out.push('∓');
                index = next;
            }
            "times" => {
                out.push('×');
                index = next;
            }
            "cdot" => {
                out.push('·');
                index = next;
            }
            "div" => {
                out.push('÷');
                index = next;
            }
            "le" | "leq" => {
                out.push('≤');
                index = next;
            }
            "ge" | "geq" => {
                out.push('≥');
                index = next;
            }
            "ne" | "neq" => {
                out.push('≠');
                index = next;
            }
            "approx" => {
                out.push('≈');
                index = next;
            }
            "to" | "rightarrow" => {
                out.push('→');
                index = next;
            }
            "leftarrow" => {
                out.push('←');
                index = next;
            }
            "Leftrightarrow" => {
                out.push('↔');
                index = next;
            }
            "forall" => {
                out.push('∀');
                index = next;
            }
            "exists" => {
                out.push('∃');
                index = next;
            }
            "in" => {
                out.push('∈');
                index = next;
            }
            "notin" => {
                out.push('∉');
                index = next;
            }
            "subset" => {
                out.push('⊂');
                index = next;
            }
            "supset" => {
                out.push('⊃');
                index = next;
            }
            "cup" => {
                out.push('∪');
                index = next;
            }
            "cap" => {
                out.push('∩');
                index = next;
            }
            "partial" => {
                out.push('∂');
                index = next;
            }
            "nabla" => {
                out.push('∇');
                index = next;
            }
            "ell" => {
                out.push('ℓ');
                index = next;
            }
            "," | ";" | ":" | "!" | " " => {
                out.push(' ');
                index = next;
            }
            _ => {
                out.push('\\');
                out.push_str(&command);
                index = next;
            }
        }
    }
    out.trim().to_string()
}

fn read_command(chars: &[char], start: usize) -> Option<(String, usize)> {
    if chars.get(start) != Some(&'\\') {
        return None;
    }
    let mut end = start + 1;
    while end < chars.len() && chars[end].is_ascii_alphabetic() {
        end += 1;
    }
    if end == start + 1 {
        if let Some(ch) = chars.get(end) {
            return Some((ch.to_string(), end + 1));
        }
        return None;
    }
    Some((chars[start + 1..end].iter().collect(), end))
}

fn read_group(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut index = start;
    while chars.get(index).is_some_and(|ch| ch.is_whitespace()) {
        index += 1;
    }
    if chars.get(index) != Some(&'{') {
        return None;
    }
    let mut depth = 0usize;
    let mut out = String::new();
    while index < chars.len() {
        match chars[index] {
            '{' => {
                depth += 1;
                if depth > 1 {
                    out.push('{');
                }
            }
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some((out, index + 1));
                }
                out.push('}');
            }
            ch => out.push(ch),
        }
        index += 1;
    }
    None
}

fn push_super_sub(out: &mut String, chars: &[char], index: &mut usize) {
    let ch = chars[*index];
    if (ch == '^' || ch == '_') && *index + 1 < chars.len() {
        if chars[*index + 1] == '{'
            && let Some((inner, rest)) = read_group(chars, *index + 1)
        {
            let mapped: String = inner
                .chars()
                .filter_map(|item| {
                    if ch == '^' {
                        superscript(item)
                    } else {
                        subscript(item)
                    }
                })
                .collect();
            if !mapped.is_empty() {
                out.push_str(&mapped);
                *index = rest;
                return;
            }
        }
        let next = chars[*index + 1];
        if let Some(mapped) = if ch == '^' {
            superscript(next)
        } else {
            subscript(next)
        } {
            out.push(mapped);
            *index += 2;
            return;
        }
    }
    out.push(ch);
    *index += 1;
}

fn superscript(ch: char) -> Option<char> {
    Some(match ch {
        '0' => '⁰',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '4' => '⁴',
        '5' => '⁵',
        '6' => '⁶',
        '7' => '⁷',
        '8' => '⁸',
        '9' => '⁹',
        '+' => '⁺',
        '-' => '⁻',
        '=' => '⁼',
        '(' => '⁽',
        ')' => '⁾',
        'n' => 'ⁿ',
        'i' => 'ⁱ',
        _ => return None,
    })
}

fn subscript(ch: char) -> Option<char> {
    Some(match ch {
        '0' => '₀',
        '1' => '₁',
        '2' => '₂',
        '3' => '₃',
        '4' => '₄',
        '5' => '₅',
        '6' => '₆',
        '7' => '₇',
        '8' => '₈',
        '9' => '₉',
        '+' => '₊',
        '-' => '₋',
        '=' => '₌',
        '(' => '₍',
        ')' => '₎',
        'a' => 'ₐ',
        'e' => 'ₑ',
        'i' => 'ᵢ',
        'o' => 'ₒ',
        'x' => 'ₓ',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_common_tex() {
        assert_eq!(format_math("x^2 + \\alpha"), "x² + α");
        assert_eq!(format_math("\\frac{a}{b}"), "a⁄b");
        assert_eq!(format_math("\\sqrt{x + 1}"), "√(x + 1)");
        assert_eq!(format_math("\\sum_{i=0}^n i"), "∑ᵢ₌₀ⁿ i");
        assert_eq!(format_math("\\unknown{x}"), "\\unknown{x}");
    }
}
