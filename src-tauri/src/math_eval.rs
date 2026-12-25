//! Avaliador matemático offline determinístico (< 1 ms) para a barra de pesquisa do Asmonux.Assis.
//! Suporta +, -, *, /, ^, %, parênteses, raiz quadrada, funções trigonométricas/log,
//! porcentagens cotidianas ("15% de 200", "200 + 10%", "200 - 15%") e decimais no padrão pt-BR ("3,5 * 2").

#[derive(Debug, Clone, PartialEq)]
pub struct MathEvaluation {
    pub expression: String,
    pub value: f64,
    pub formatted: String,
}

/// Avalia uma ou várias contas básicas separadas por `;` (ex.: `"2+2"` ou `"2+2; 15*4; 15% de 200"`).
/// Retorna `None` se nenhuma parte for uma conta válida (ou se houver texto não-matemático em lote).
pub fn try_evaluate_math_batch(input: &str) -> Option<Result<Vec<MathEvaluation>, String>> {
    let trimmed = input.trim();
    if trimmed.contains(';') {
        let parts: Vec<&str> = trimmed
            .split(';')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
        if parts.len() >= 2 {
            let mut results = Vec::with_capacity(parts.len());
            for p in parts {
                match try_evaluate_math(p)? {
                    Ok(ev) => results.push(ev),
                    Err(e) => return Some(Err(format!("{} -> {}", p, e))),
                }
            }
            return Some(Ok(results));
        }
    }
    try_evaluate_math(trimmed).map(|res| res.map(|ev| vec![ev]))
}

/// Extrai e resolve uma conta básica/científica a partir de texto livre do usuário.
/// Retorna `None` quando o texto não é uma conta (ex.: datas, URLs, frases comuns ou um número solto).
pub fn try_evaluate_math(input: &str) -> Option<Result<MathEvaluation, String>> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_lowercase();
    if lower.contains("http://") || lower.contains("https://") || lower.contains("://") {
        return None;
    }

    // Não interceptar datas como 25/12/2026 ou 2026-12-25.
    if looks_like_date(trimmed) {
        return None;
    }

    let cleaned = strip_math_phrases(&lower)?;
    let normalized = normalize_math_text(&cleaned);

    // Exige pelo menos um operador ou função matemática (um número solto como "42" não é conta).
    let has_op_or_fn = normalized.contains('+')
        || normalized.contains('-')
        || normalized.contains('*')
        || normalized.contains('/')
        || normalized.contains('^')
        || normalized.contains('%')
        || normalized.contains("sqrt(")
        || normalized.contains("abs(")
        || normalized.contains("sin(")
        || normalized.contains("cos(")
        || normalized.contains("tan(")
        || normalized.contains("log(")
        || normalized.contains("ln(")
        || normalized.contains("round(");
    if !has_op_or_fn {
        return None;
    }

    let tokens = tokenize(&normalized)?;
    // Rejeita se só sobrou um número único (ex.: "-5").
    let operator_count = tokens
        .iter()
        .filter(|t| matches!(t, Token::Plus | Token::Minus | Token::Mul | Token::Div | Token::Pow | Token::Percent | Token::Func(_)))
        .count();
    let number_count = tokens
        .iter()
        .filter(|t| matches!(t, Token::Number(_) | Token::Const(_)))
        .count();
    if number_count == 0 || operator_count == 0 {
        return None;
    }
    if number_count == 1
        && tokens.len() == 2
        && matches!(tokens.first(), Some(Token::Minus | Token::Plus))
    {
        return None;
    }

    let mut parser = Parser::new(&tokens);
    let result = match parser.parse_expr() {
        Ok(val) if parser.is_at_end() => val,
        Ok(_) => return None,
        Err(MathErr::DivByZero) => return Some(Err("Não é possível dividir por zero.".to_string())),
        Err(MathErr::Domain(msg)) => return Some(Err(msg)),
        Err(MathErr::Syntax) => return None,
    };

    if !result.is_finite() {
        return Some(Err("Resultado fora do limite numérico (infinito ou indefinido).".to_string()));
    }

    let formatted = format_pt_number(result);
    Some(Ok(MathEvaluation {
        expression: pretty_expression(&cleaned),
        value: result,
        formatted,
    }))
}

fn looks_like_date(s: &str) -> bool {
    let t = s.trim();
    let parts_slash: Vec<&str> = t.split('/').collect();
    if parts_slash.len() == 3
        && parts_slash.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        && parts_slash[0].len() <= 2
        && parts_slash[1].len() <= 2
        && (parts_slash[2].len() == 2 || parts_slash[2].len() == 4)
    {
        return true;
    }
    let parts_dash: Vec<&str> = t.split('-').collect();
    if parts_dash.len() == 3
        && parts_dash.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        && parts_dash[0].len() == 4
        && parts_dash[1].len() == 2
        && parts_dash[2].len() == 2
    {
        return true;
    }
    false
}

fn strip_math_phrases(lower: &str) -> Option<String> {
    let mut s = lower.trim().trim_end_matches(['?', '!', '.', '=', ' ']).trim().to_string();

    const PREFIXES: &[&str] = &[
        "quanto que e ",
        "quanto que é ",
        "quanto e ",
        "quanto é ",
        "quanto da ",
        "quanto dá ",
        "quanto fica ",
        "quanto vale ",
        "qual o resultado de ",
        "qual e o resultado de ",
        "qual é o resultado de ",
        "processar conta ",
        "processar contas ",
        "resolver conta ",
        "calcular: ",
        "calcule: ",
        "conta: ",
        "calcule ",
        "calcula ",
        "calcular ",
        "resolva ",
        "resolve ",
        "resolver ",
        "faca a conta ",
        "faça a conta ",
        "faz a conta ",
        "conta ",
        "calc ",
    ];
    loop {
        let mut changed = false;
        for p in PREFIXES {
            if let Some(rest) = s.strip_prefix(p) {
                s = rest.trim().to_string();
                changed = true;
                break;
            }
        }
        if !changed {
            break;
        }
    }

    if s.is_empty() {
        return None;
    }

    // Frases verbais em português: "soma 10 e 20", "multiplica 6 por 7", "divide 100 por 4", "subtrai 12 de 50"
    for p in ["soma de ", "soma ", "somar ", "some "] {
        if let Some(rest) = s.strip_prefix(p) {
            s = rest.replace(" com ", " + ").replace(" e ", " + ");
            break;
        }
    }
    for p in ["multiplicacao de ", "multiplicação de ", "multiplique ", "multiplica ", "multiplicar "] {
        if let Some(rest) = s.strip_prefix(p) {
            s = rest.replace(" por ", " * ").replace(" vezes ", " * ").replace(" e ", " * ");
            break;
        }
    }
    for p in ["divisao de ", "divisão de ", "divida ", "divide ", "dividir "] {
        if let Some(rest) = s.strip_prefix(p) {
            s = rest.replace(" por ", " / ").replace(" entre ", " / ");
            break;
        }
    }
    for p in ["subtracao de ", "subtração de ", "subtraia ", "subtrai ", "subtrair "] {
        if let Some(rest) = s.strip_prefix(p) {
            if let Some((a, b)) = rest.split_once(" de ") {
                s = format!("{} - {}", b.trim(), a.trim());
            } else {
                s = rest.replace(" menos ", " - ");
            }
            break;
        }
    }

    // Converte formas naturais em português para expressão padrão:
    // "raiz quadrada de 144" / "raiz de 144" -> "sqrt(144)"
    for kw in ["raiz quadrada de ", "raiz de "] {
        while let Some(idx) = s.find(kw) {
            let after = s[idx + kw.len()..].trim_start();
            let num_len = after
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == ',' || *c == '.')
                .count();
            if num_len == 0 {
                break;
            }
            let num = &after[..num_len];
            let tail = &after[num_len..];
            s = format!("{}sqrt({}){}", &s[..idx], num, tail);
        }
    }

    // "15% de 200" -> "(15%)*200"
    s = s.replace("% de ", "% * ");
    s = s.replace(" por cento de ", "% * ");
    s = s.replace(" por cento", "%");
    s = s.replace(" dividido por ", " / ");
    s = s.replace(" vezes ", " * ");
    s = s.replace(" mais ", " + ");
    s = s.replace(" menos ", " - ");
    s = s.replace(" elevado a ", " ^ ");

    Some(s)
}

fn normalize_math_text(s: &str) -> String {
    let mut out = s
        .replace('×', "*")
        .replace('÷', "/")
        .replace('−', "-")
        .replace("**", "^");

    // Trata `x` ou `:` como multiplicação/divisão apenas quando entre dígitos/parênteses/espaços
    let chars: Vec<char> = out.chars().collect();
    let mut rebuilt = String::with_capacity(out.len());
    for (i, &c) in chars.iter().enumerate() {
        if (c == 'x' || c == ':') && is_between_operands(&chars, i) {
            rebuilt.push(if c == 'x' { '*' } else { '/' });
        } else {
            rebuilt.push(c);
        }
    }
    out = rebuilt;

    // Normaliza números no padrão pt-BR:
    // - "1.250,50" -> "1250.50"
    // - "3,5" -> "3.5"
    normalize_pt_decimals(&out)
}

fn is_between_operands(chars: &[char], idx: usize) -> bool {
    let left = chars[..idx].iter().rev().find(|c| !c.is_whitespace());
    let right = chars[idx + 1..].iter().find(|c| !c.is_whitespace());
    let ok_left = matches!(left, Some(c) if c.is_ascii_digit() || *c == ')' || *c == '%');
    let ok_right = matches!(right, Some(c) if c.is_ascii_digit() || *c == '(' || *c == '-' || *c == '+');
    ok_left && ok_right
}

fn normalize_pt_decimals(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == '.' || bytes[i] == ',') {
                i += 1;
            }
            let raw: String = bytes[start..i].iter().collect();
            if raw.contains(',') {
                // Padrão brasileiro: pontos são separador de milhar, vírgula é decimal.
                let fixed = raw.replace('.', "").replace(',', ".");
                out.push_str(&fixed);
            } else {
                out.push_str(&raw);
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

fn pretty_expression(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Const(f64),
    Func(String),
    Plus,
    Minus,
    Mul,
    Div,
    Pow,
    Percent,
    LParen,
    RParen,
}

fn tokenize(s: &str) -> Option<Vec<Token>> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() || c == '.' {
            let start = i;
            let mut dots = 0;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                if chars[i] == '.' {
                    dots += 1;
                }
                i += 1;
            }
            if dots > 1 {
                return None;
            }
            let num: f64 = chars[start..i].iter().collect::<String>().parse().ok()?;
            tokens.push(Token::Number(num));
            continue;
        }
        if c.is_ascii_alphabetic() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            match word.as_str() {
                "pi" => tokens.push(Token::Const(std::f64::consts::PI)),
                "e" => tokens.push(Token::Const(std::f64::consts::E)),
                "sqrt" | "raiz" | "abs" | "round" | "sin" | "cos" | "tan" | "log" | "ln" => {
                    tokens.push(Token::Func(word));
                }
                _ => return None, // Palavra desconhecida: não é uma expressão matemática pura.
            }
            continue;
        }
        match c {
            '+' => tokens.push(Token::Plus),
            '-' => tokens.push(Token::Minus),
            '*' => tokens.push(Token::Mul),
            '/' => tokens.push(Token::Div),
            '^' => tokens.push(Token::Pow),
            '%' => tokens.push(Token::Percent),
            '(' => tokens.push(Token::LParen),
            ')' => tokens.push(Token::RParen),
            _ => return None,
        }
        i += 1;
    }
    Some(tokens)
}

enum MathErr {
    Syntax,
    DivByZero,
    Domain(String),
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(tokens: &'a [Token]) -> Self {
        Self { tokens, pos: 0 }
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn is_at_end(&self) -> bool {
        self.pos >= self.tokens.len()
    }

    fn bump(&mut self) -> Option<&Token> {
        let tok = self.tokens.get(self.pos);
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    /// expr := term ( ('+' | '-') term_with_pct )*
    /// Trata `200 + 10%` como `200 + (200 * 0.10)` e `200 - 15%` como `200 - (200 * 0.15)`!
    fn parse_expr(&mut self) -> Result<f64, MathErr> {
        let mut left = self.parse_term()?;
        while let Some(op @ (Token::Plus | Token::Minus)) = self.peek().cloned() {
            self.bump();
            let (right, was_bare_percent) = self.parse_term_tracking_percent()?;
            let delta = if was_bare_percent { left * right } else { right };
            left = match op {
                Token::Plus => left + delta,
                Token::Minus => left - delta,
                _ => unreachable!(),
            };
        }
        Ok(left)
    }

    fn parse_term_tracking_percent(&mut self) -> Result<(f64, bool), MathErr> {
        let start = self.pos;
        let val = self.parse_term()?;
        // Bare percent como `10%` após `+` ou `-`: exatamente `[Number, Percent]` sem outros operadores no termo.
        let is_bare_pct = self.pos == start + 2
            && matches!(self.tokens.get(start), Some(Token::Number(_)))
            && matches!(self.tokens.get(start + 1), Some(Token::Percent));
        Ok((val, is_bare_pct))
    }

    fn parse_term(&mut self) -> Result<f64, MathErr> {
        let mut left = self.parse_power()?;
        loop {
            match self.peek() {
                Some(Token::Mul) => {
                    self.bump();
                    left *= self.parse_power()?;
                }
                Some(Token::Div) => {
                    self.bump();
                    let rhs = self.parse_power()?;
                    if rhs.abs() < 1e-15 {
                        return Err(MathErr::DivByZero);
                    }
                    left /= rhs;
                }
                // Multiplicação implícita: `2(3+4)` ou `2pi`
                Some(Token::LParen | Token::Const(_) | Token::Func(_)) => {
                    left *= self.parse_power()?;
                }
                _ => break,
            }
        }
        Ok(left)
    }

    fn parse_power(&mut self) -> Result<f64, MathErr> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Token::Pow)) {
            self.bump();
            let exp = self.parse_power()?; // Associativo à direita: 2^3^2 = 512
            Ok(base.powf(exp))
        } else {
            Ok(base)
        }
    }

    fn parse_unary(&mut self) -> Result<f64, MathErr> {
        match self.peek() {
            Some(Token::Plus) => {
                self.bump();
                self.parse_unary()
            }
            Some(Token::Minus) => {
                self.bump();
                Ok(-self.parse_unary()?)
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<f64, MathErr> {
        let mut val = self.parse_primary()?;
        while matches!(self.peek(), Some(Token::Percent)) {
            self.bump();
            val /= 100.0;
        }
        Ok(val)
    }

    fn parse_primary(&mut self) -> Result<f64, MathErr> {
        match self.bump().cloned() {
            Some(Token::Number(n)) | Some(Token::Const(n)) => Ok(n),
            Some(Token::LParen) => {
                let val = self.parse_expr()?;
                if !matches!(self.bump(), Some(Token::RParen)) {
                    return Err(MathErr::Syntax);
                }
                Ok(val)
            }
            Some(Token::Func(name)) => {
                if !matches!(self.bump(), Some(Token::LParen)) {
                    return Err(MathErr::Syntax);
                }
                let arg = self.parse_expr()?;
                if !matches!(self.bump(), Some(Token::RParen)) {
                    return Err(MathErr::Syntax);
                }
                match name.as_str() {
                    "sqrt" | "raiz" => {
                        if arg < 0.0 {
                            Err(MathErr::Domain("Raiz quadrada de número negativo não é real.".to_string()))
                        } else {
                            Ok(arg.sqrt())
                        }
                    }
                    "abs" => Ok(arg.abs()),
                    "round" => Ok(arg.round()),
                    "sin" => Ok(arg.to_radians().sin()),
                    "cos" => Ok(arg.to_radians().cos()),
                    "tan" => Ok(arg.to_radians().tan()),
                    "log" => {
                        if arg <= 0.0 {
                            Err(MathErr::Domain("Logaritmo exige número maior que zero.".to_string()))
                        } else {
                            Ok(arg.log10())
                        }
                    }
                    "ln" => {
                        if arg <= 0.0 {
                            Err(MathErr::Domain("Logaritmo natural exige número maior que zero.".to_string()))
                        } else {
                            Ok(arg.ln())
                        }
                    }
                    _ => Err(MathErr::Syntax),
                }
            }
            _ => Err(MathErr::Syntax),
        }
    }
}

pub fn format_pt_number(v: f64) -> String {
    let cleaned = if v.abs() < 1e-12 { 0.0 } else { v };
    if (cleaned - cleaned.round()).abs() < 1e-10 && cleaned.abs() < 1e15 {
        format_int_thousands(cleaned.round() as i64)
    } else {
        let s = format!("{:.6}", cleaned);
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        if let Some((int_part, frac)) = trimmed.split_once('.') {
            if let Ok(iv) = int_part.parse::<i64>() {
                let sign = if cleaned < 0.0 && iv == 0 { "-" } else { "" };
                return format!("{}{},{}", sign, format_int_thousands(iv), frac);
            }
        }
        trimmed.replace('.', ",")
    }
}

fn format_int_thousands(n: i64) -> String {
    let neg = n < 0;
    let digits = n.unsigned_abs().to_string();
    if digits.len() <= 4 {
        return if neg { format!("-{}", digits) } else { digits };
    }
    let mut out = String::new();
    for (idx, ch) in digits.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    let formatted: String = out.chars().rev().collect();
    if neg { format!("-{}", formatted) } else { formatted }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok_fmt(expr: &str) -> String {
        try_evaluate_math(expr)
            .expect("deveria reconhecer como conta")
            .expect("deveria calcular sem erro")
            .formatted
    }

    #[test]
    fn evaluates_basic_arithmetic_and_parentheses() {
        assert_eq!(ok_fmt("2+2"), "4");
        assert_eq!(ok_fmt("15 * 4"), "60");
        assert_eq!(ok_fmt("(12 + 8) * 3 - 5"), "55");
        assert_eq!(ok_fmt("2^10"), "1024");
        assert_eq!(ok_fmt("2**8"), "256");
        assert_eq!(ok_fmt("100 / 4"), "25");
        assert_eq!(ok_fmt("100 / 3"), "33,333333");
    }

    #[test]
    fn evaluates_portuguese_phrases_percentages_and_brazilian_decimals() {
        assert_eq!(ok_fmt("quanto é 25 x 4?"), "100");
        assert_eq!(ok_fmt("calcule 3,5 * 2"), "7");
        assert_eq!(ok_fmt("1.250,50 + 300"), "1550,5");
        assert_eq!(ok_fmt("15% de 200"), "30");
        assert_eq!(ok_fmt("200 + 10%"), "220");
        assert_eq!(ok_fmt("200 - 15%"), "170");
        assert_eq!(ok_fmt("raiz quadrada de 144"), "12");
        assert_eq!(ok_fmt("sqrt(81) + 1"), "10");
        assert_eq!(ok_fmt("quanto dá 15000 + 5000?"), "20.000");
        assert_eq!(ok_fmt("soma 10 e 20"), "30");
        assert_eq!(ok_fmt("multiplique 6 por 7"), "42");
        assert_eq!(ok_fmt("divida 100 por 4"), "25");
        assert_eq!(ok_fmt("subtraia 12 de 50"), "38");
        let batch = try_evaluate_math_batch("2+2; 10*5; 15% de 200").unwrap().unwrap();
        assert_eq!(batch.len(), 3);
        assert_eq!(batch[0].formatted, "4");
        assert_eq!(batch[1].formatted, "50");
        assert_eq!(batch[2].formatted, "30");
    }

    #[test]
    fn handles_division_by_zero_and_ignores_non_math_inputs() {
        let err = try_evaluate_math("10 / 0").unwrap().unwrap_err();
        assert!(err.contains("dividir por zero"));
        assert!(try_evaluate_math("25/12/2026").is_none());
        assert!(try_evaluate_math("2026-12-25").is_none());
        assert!(try_evaluate_math("42").is_none());
        assert!(try_evaluate_math("abra a calculadora").is_none());
        assert!(try_evaluate_math("https://example.com/1+2").is_none());
    }
}
