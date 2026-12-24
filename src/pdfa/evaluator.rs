//! Safe mini-evaluator for veraPDF feature-model test expressions.
//!
//! Grammar supported (matching the TS evaluator exactly):
//!
//!   prop != null                prop == "literal"        prop == 3
//!   prop != true                prop == false            prop == true
//!   /regex/flags.test(prop)     a || b || ...            a && b
//!   ( ... )                     cond ? then : else

use regex::RegexBuilder;
use serde_json::Value;
use std::collections::HashMap;

pub type PropertyBag = HashMap<String, Value>;

// ─── Tokenizer ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Op(String),
    Str(String),
    Num(f64),
    RegexTest {
        pattern: String,
        flags: String,
        arg: String,
    },
    Ident(String),
}

fn tokenize(src: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = src.chars().collect();
    let n = chars.len();
    let mut i = 0;
    let mut tokens = Vec::new();

    while i < n {
        let c = chars[i];

        // whitespace
        if c == ' ' || c == '\t' || c == '\n' || c == '\r' {
            i += 1;
            continue;
        }

        // two-char operators
        if i + 1 < n {
            let two: String = chars[i..i + 2].iter().collect();
            if two == "||" || two == "&&" || two == "==" || two == "!=" {
                tokens.push(Token::Op(two));
                i += 2;
                continue;
            }
        }

        // single-char operators
        if c == '(' || c == ')' || c == '?' || c == ':' {
            tokens.push(Token::Op(c.to_string()));
            i += 1;
            continue;
        }

        // string literal "..."
        if c == '"' {
            let mut j = i + 1;
            let mut val = String::new();
            while j < n && chars[j] != '"' {
                if chars[j] == '\\' && j + 1 < n {
                    val.push(chars[j + 1]);
                    j += 2;
                } else {
                    val.push(chars[j]);
                    j += 1;
                }
            }
            if j >= n {
                return Err(format!("Unterminated string literal in expression: {src}"));
            }
            tokens.push(Token::Str(val));
            i = j + 1;
            continue;
        }

        // regex literal /pattern/flags.test(arg)
        if c == '/' {
            let mut j = i + 1;
            let mut pattern = String::new();
            let mut in_class = false;
            while j < n {
                let ch = chars[j];
                if ch == '\\' && j + 1 < n {
                    pattern.push(ch);
                    pattern.push(chars[j + 1]);
                    j += 2;
                    continue;
                }
                if ch == '[' {
                    in_class = true;
                } else if ch == ']' {
                    in_class = false;
                } else if ch == '/' && !in_class {
                    break;
                }
                pattern.push(ch);
                j += 1;
            }
            if j >= n || chars[j] != '/' {
                return Err(format!("Unterminated regex literal in expression: {src}"));
            }
            j += 1; // consume closing /
                    // optional flags
            let mut flags = String::new();
            while j < n && chars[j].is_ascii_alphabetic() {
                flags.push(chars[j]);
                j += 1;
            }
            // expect .test(IDENT)
            let rest: String = chars[j..].iter().collect();
            static DOT_TEST_RE: once_cell::sync::Lazy<regex::Regex> =
                once_cell::sync::Lazy::new(|| {
                    regex::Regex::new(r"^\.test\(\s*([A-Za-z_]\w*)\s*\)").unwrap()
                });
            let m = DOT_TEST_RE.captures(&rest).ok_or_else(|| {
                format!("Expected .test(prop) after regex literal in expression: {src}")
            })?;
            let arg = m[1].to_string();
            j += m[0].len();
            tokens.push(Token::RegexTest {
                pattern,
                flags,
                arg,
            });
            i = j;
            continue;
        }

        // number literal
        if c.is_ascii_digit() {
            let mut j = i;
            while j < n && (chars[j].is_ascii_digit() || chars[j] == '.') {
                j += 1;
            }
            let num_str: String = chars[i..j].iter().collect();
            let num: f64 = num_str
                .parse()
                .map_err(|_| format!("Invalid number '{num_str}' in expression: {src}"))?;
            tokens.push(Token::Num(num));
            i = j;
            continue;
        }

        // identifier or keyword
        if c.is_ascii_alphabetic() || c == '_' {
            let mut j = i;
            while j < n && (chars[j].is_alphanumeric() || chars[j] == '_') {
                j += 1;
            }
            let word: String = chars[i..j].iter().collect();
            tokens.push(Token::Ident(word));
            i = j;
            continue;
        }

        return Err(format!("Unexpected character '{c}' in expression: {src}"));
    }

    Ok(tokens)
}

// ─── Parser / evaluator ──────────────────────────────────────────────────────

struct EvalState<'a> {
    tokens: &'a [Token],
    pos: usize,
    bag: &'a PropertyBag,
}

impl<'a> EvalState<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn is_op(&self, value: &str) -> bool {
        matches!(self.peek(), Some(Token::Op(v)) if v == value)
    }

    fn consume_op(&mut self, value: &str) -> bool {
        if self.is_op(value) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
}

/// or := and ('||' and)*
fn parse_or(st: &mut EvalState) -> Result<bool, String> {
    let mut left = parse_and(st)?;
    while st.is_op("||") {
        st.pos += 1;
        let right = parse_and(st)?;
        left = left || right;
    }
    Ok(left)
}

/// and := ternary ('&&' ternary)*
fn parse_and(st: &mut EvalState) -> Result<bool, String> {
    let mut left = parse_ternary(st)?;
    while st.is_op("&&") {
        st.pos += 1;
        let right = parse_ternary(st)?;
        left = left && right;
    }
    Ok(left)
}

/// ternary := comparison ('?' or ':' or)?
fn parse_ternary(st: &mut EvalState) -> Result<bool, String> {
    let cond = parse_comparison(st)?;
    if st.consume_op("?") {
        let then_val = parse_or(st)?;
        if !st.consume_op(":") {
            return Err("Expected \":\" in ternary expression".to_string());
        }
        let else_val = parse_or(st)?;
        return Ok(if cond { then_val } else { else_val });
    }
    Ok(cond)
}

/// comparison := '(' or ')' | regexTest | IDENT (('=='|'!=') operand)?
fn parse_comparison(st: &mut EvalState) -> Result<bool, String> {
    // parenthesised sub-expression
    if st.consume_op("(") {
        let inner = parse_or(st)?;
        if !st.consume_op(")") {
            return Err("Expected closing \")\" in expression".to_string());
        }
        return Ok(inner);
    }

    let tok = st
        .peek()
        .cloned()
        .ok_or_else(|| "Unexpected end of expression".to_string())?;

    match tok {
        Token::RegexTest {
            pattern,
            flags,
            arg,
        } => {
            st.pos += 1;
            let prop_val = st.bag.get(&arg);
            match prop_val {
                None => return Ok(false),
                Some(Value::Null) => return Ok(false),
                _ => {}
            }
            let s = json_to_str(prop_val.unwrap());
            let re = build_regex(&pattern, &flags)?;
            Ok(re.is_match(&s))
        }

        Token::Ident(name) if name != "null" && name != "true" && name != "false" => {
            st.pos += 1;
            let prop_value = st.bag.get(&name);
            // check for comparison operator
            let op_opt = match st.peek() {
                Some(Token::Op(v)) if v == "==" || v == "!=" => Some(v.clone()),
                _ => None,
            };
            if let Some(op) = op_opt {
                st.pos += 1;
                let rhs = parse_operand(st)?;
                let equal = compare_equality(prop_value, &rhs);
                return Ok(if op == "==" { equal } else { !equal });
            }
            // bare ident → truthiness
            Ok(json_truthy(prop_value))
        }

        _ => Err(format!("Unexpected token at comparison: {tok:?}")),
    }
}

#[derive(Debug, Clone)]
enum Operand {
    Null,
    Bool(bool),
    Str(String),
    Num(f64),
}

fn parse_operand(st: &mut EvalState) -> Result<Operand, String> {
    let tok = st
        .peek()
        .cloned()
        .ok_or_else(|| "Unexpected end of expression while reading operand".to_string())?;
    st.pos += 1;
    match tok {
        Token::Str(s) => Ok(Operand::Str(s)),
        Token::Num(n) => Ok(Operand::Num(n)),
        Token::Ident(ref kw) => match kw.as_str() {
            "null" => Ok(Operand::Null),
            "true" => Ok(Operand::Bool(true)),
            "false" => Ok(Operand::Bool(false)),
            other => Err(format!("Unexpected identifier operand '{other}'")),
        },
        other => Err(format!("Unexpected operand token: {other:?}")),
    }
}

fn compare_equality(prop_value: Option<&Value>, rhs: &Operand) -> bool {
    match rhs {
        Operand::Null => matches!(prop_value, None | Some(Value::Null)),
        Operand::Bool(b) => match prop_value {
            Some(Value::Bool(v)) => v == b,
            _ => false,
        },
        Operand::Str(s) => match prop_value {
            Some(Value::String(v)) => v == s,
            _ => false,
        },
        Operand::Num(n) => match prop_value {
            Some(Value::Number(v)) => v.as_f64() == Some(*n),
            Some(Value::String(v)) => v.parse::<f64>() == Ok(*n),
            _ => false,
        },
    }
}

fn json_truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(_)) => true,
    }
}

fn json_to_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => v.to_string(),
    }
}

fn build_regex(pattern: &str, flags: &str) -> Result<regex::Regex, String> {
    let mut b = RegexBuilder::new(pattern);
    for f in flags.chars() {
        match f {
            'i' => {
                b.case_insensitive(true);
            }
            'm' => {
                b.multi_line(true);
            }
            _ => {} // ignore unsupported flags silently
        }
    }
    b.build()
        .map_err(|e| format!("Invalid regex /{pattern}/{flags}: {e}"))
}

/// Evaluate a veraPDF test expression against a property bag.
/// Returns `Ok(true)` when the rule is satisfied for that bag instance.
pub fn eval_expr(expr: &str, bag: &PropertyBag) -> Result<bool, String> {
    let tokens = tokenize(expr.trim())?;
    let mut st = EvalState {
        tokens: &tokens,
        pos: 0,
        bag,
    };
    let result = parse_or(&mut st)?;
    if st.pos != tokens.len() {
        return Err(format!("Trailing tokens after parsing expression: {expr}"));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bag(pairs: &[(&str, Value)]) -> PropertyBag {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn test_simple_equality() {
        let b = bag(&[("x", json!("hello"))]);
        assert!(eval_expr("x == \"hello\"", &b).unwrap());
        assert!(!eval_expr("x == \"world\"", &b).unwrap());
    }

    #[test]
    fn test_null_comparison() {
        let b = bag(&[]);
        assert!(eval_expr("x == null", &b).unwrap());
        assert!(!eval_expr("x != null", &b).unwrap());
    }

    #[test]
    fn test_bool_comparison() {
        let b = bag(&[("flag", json!(true))]);
        assert!(eval_expr("flag == true", &b).unwrap());
        assert!(!eval_expr("flag == false", &b).unwrap());
        assert!(!eval_expr("flag != true", &b).unwrap());
    }

    #[test]
    fn test_number_comparison() {
        let b = bag(&[("part", json!(3))]);
        assert!(eval_expr("part == 3", &b).unwrap());
        assert!(!eval_expr("part == 2", &b).unwrap());
    }

    #[test]
    fn test_numeric_string_coercion() {
        let b = bag(&[("part", json!("3"))]);
        assert!(eval_expr("part == 3", &b).unwrap());
    }

    #[test]
    fn test_or_and() {
        let b = bag(&[("S", json!("GoTo"))]);
        assert!(eval_expr("S == \"GoTo\" || S == \"GoToR\"", &b).unwrap());
        let b2 = bag(&[("a", json!(true)), ("b", json!(false))]);
        assert!(!eval_expr("a == true && b == true", &b2).unwrap());
        assert!(eval_expr("a == true && b == false", &b2).unwrap());
    }

    #[test]
    fn test_ternary() {
        let b = bag(&[("isLinearized", json!(false)), ("lastID", json!("abc"))]);
        assert!(eval_expr(
            "(isLinearized==true)?(firstPageID!=null):(lastID!=null)",
            &b
        )
        .unwrap());

        let b2 = bag(&[("isLinearized", json!(false))]);
        assert!(!eval_expr(
            "(isLinearized==true)?(firstPageID!=null):(lastID!=null)",
            &b2
        )
        .unwrap());
    }

    #[test]
    fn test_parens() {
        let b = bag(&[("a", json!(true)), ("b", json!(false))]);
        assert!(eval_expr("(a == true)", &b).unwrap());
        assert!(!eval_expr("(a == false)", &b).unwrap());
    }

    #[test]
    fn test_regex_basic() {
        let b = bag(&[("Subtype", json!("text/xml"))]);
        assert!(eval_expr(
            r#"Subtype != null && /^[-\w+.]+\/[-\w+.]+$/.test(Subtype)"#,
            &b
        )
        .unwrap());
    }

    #[test]
    fn test_regex_missing_prop() {
        let b = bag(&[]);
        // missing prop → regex test returns false
        assert!(!eval_expr(r#"/^test$/.test(missing)"#, &b).unwrap());
    }

    #[test]
    fn test_regex_flags_case_insensitive() {
        let b = bag(&[("val", json!("HELLO"))]);
        assert!(eval_expr(r#"/^hello$/.test(val)"#, &b).is_ok());
        assert!(!eval_expr(r#"/^hello$/.test(val)"#, &b).unwrap());
        assert!(eval_expr(r#"/^hello$/i.test(val)"#, &b).unwrap());
    }

    #[test]
    fn test_icc_rule_complex() {
        let b = bag(&[("deviceClass", json!("prtr")), ("version", json!("4.0.0"))]);
        assert!(eval_expr(
            "(deviceClass==\"prtr\"||deviceClass==\"mntr\") && version != null",
            &b
        )
        .unwrap());

        let b2 = bag(&[("deviceClass", json!("scnr")), ("version", json!("4.0.0"))]);
        assert!(!eval_expr(
            "(deviceClass==\"prtr\"||deviceClass==\"mntr\") && version != null",
            &b2
        )
        .unwrap());
    }
}
