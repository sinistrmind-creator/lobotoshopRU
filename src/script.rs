//! Токенизатор и парсер пачек команд: комментарии, кавычки, key=value, `;`, блоки repeat/end.

#[derive(Clone, Debug)]
pub struct Tok {
    pub key: Option<String>,
    pub val: String,
    pub quoted: bool,
}

#[derive(Debug)]
pub enum Stmt {
    Cmd {
        line: usize,
        toks: Vec<Tok>,
    },
    Repeat {
        line: usize,
        count: Tok,
        var: String,
        body: Vec<Stmt>,
    },
}

pub const ESC_DOLLAR: char = '\u{1}';

fn is_hex_color(t: &str) -> bool {
    t.starts_with('#')
        && matches!(t.len() - 1, 3 | 4 | 6 | 8)
        && t[1..].chars().all(|c| c.is_ascii_hexdigit())
}

fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
        && !s.starts_with(|c: char| c.is_ascii_digit())
}

/// Разбирает одну строку на команды (разделитель `;`) и токены.
pub fn tokenize(line: &str) -> Result<Vec<Vec<Tok>>, String> {
    let cs: Vec<char> = line.chars().collect();
    let (mut i, mut cmds, mut cur) = (0, vec![], vec![]);
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == ';' {
            cmds.push(std::mem::take(&mut cur));
            i += 1;
            continue;
        }
        // комментарии: `# текст`, `#` не-цвет, `//`
        if c == '/' && cs.get(i + 1) == Some(&'/') {
            break;
        }
        if c == '#' {
            let end = cs[i..]
                .iter()
                .position(|c| c.is_whitespace() || *c == ';')
                .map_or(cs.len(), |p| i + p);
            if !is_hex_color(&cs[i..end].iter().collect::<String>()) {
                break;
            }
        }
        let (mut key, mut val, mut quoted, mut depth) = (None, String::new(), false, 0);
        while i < cs.len() {
            let c = cs[i];
            if depth == 0 && (c.is_whitespace() || c == ';') {
                break;
            }
            match c {
                '"' | '\'' if val.is_empty() || (key.is_none() && false) => {
                    let q = c;
                    i += 1;
                    quoted = true;
                    loop {
                        let Some(&ch) = cs.get(i) else {
                            return Err(format!("не закрыта кавычка {q}"));
                        };
                        i += 1;
                        if ch == q {
                            break;
                        }
                        if ch == '\\' && i < cs.len() {
                            let n = cs[i];
                            i += 1;
                            match n {
                                'n' => val.push('\n'),
                                't' => val.push('\t'),
                                '$' => val.push(ESC_DOLLAR),
                                o => val.push(o),
                            }
                        } else {
                            val.push(ch);
                        }
                    }
                    continue;
                }
                '(' => depth += 1,
                ')' if depth > 0 => depth -= 1,
                '=' if depth == 0 && key.is_none() && !quoted && is_ident(&val) => {
                    key = Some(std::mem::take(&mut val).to_lowercase());
                    i += 1;
                    continue;
                }
                _ => {}
            }
            val.push(c);
            i += 1;
        }
        if depth != 0 {
            return Err("не закрыта скобка '('".into());
        }
        cur.push(Tok { key, val, quoted });
    }
    cmds.push(cur);
    Ok(cmds.into_iter().filter(|c| !c.is_empty()).collect())
}

/// Разбирает весь скрипт. Возвращает ошибки (строка, сообщение) без выполнения.
pub fn parse(src: &str) -> Result<Vec<Stmt>, Vec<(usize, String)>> {
    let mut errs = vec![];
    // стек блоков: (line, count, var, накопленные stmt)
    let mut stack: Vec<(usize, Tok, String, Vec<Stmt>)> = vec![];
    let mut top: Vec<Stmt> = vec![];
    for (n, raw) in src.lines().enumerate() {
        let line = n + 1;
        let cmds = match tokenize(raw) {
            Ok(c) => c,
            Err(e) => {
                errs.push((line, e));
                continue;
            }
        };
        for toks in cmds {
            let name = toks[0].val.to_lowercase();
            if toks[0].key.is_some() {
                errs.push((
                    line,
                    format!(
                        "команда не может начинаться с '{}='",
                        toks[0].key.as_ref().unwrap()
                    ),
                ));
            } else if name == "repeat" {
                if toks.len() < 2 {
                    errs.push((
                        line,
                        "repeat: нужно число повторов. Синтаксис: repeat N [переменная]".into(),
                    ));
                    continue;
                }
                let var = toks.get(2).map_or("i".to_string(), |t| t.val.clone());
                stack.push((line, toks[1].clone(), var, std::mem::take(&mut top)));
            } else if name == "end" {
                match stack.pop() {
                    Some((l, count, var, outer)) => {
                        let body = std::mem::replace(&mut top, outer);
                        top.push(Stmt::Repeat {
                            line: l,
                            count,
                            var,
                            body,
                        });
                    }
                    None => errs.push((line, "end без repeat".into())),
                }
            } else {
                top.push(Stmt::Cmd { line, toks });
            }
        }
    }
    for (l, ..) in &stack {
        errs.push((*l, "repeat без закрывающего end".into()));
    }
    if errs.is_empty() {
        Ok(top)
    } else {
        Err(errs)
    }
}

/// Мини-калькулятор для выражений в скобках: + - * / % ( ), min max abs round floor ceil sqrt.
pub fn eval(src: &str, var: &dyn Fn(&str) -> Option<f64>) -> Result<f64, String> {
    struct P<'a> {
        s: Vec<char>,
        i: usize,
        var: &'a dyn Fn(&str) -> Option<f64>,
    }
    impl P<'_> {
        fn ws(&mut self) {
            while self.s.get(self.i).is_some_and(|c| c.is_whitespace()) {
                self.i += 1;
            }
        }
        fn peek(&mut self) -> Option<char> {
            self.ws();
            self.s.get(self.i).copied()
        }
        fn expr(&mut self) -> Result<f64, String> {
            let mut v = self.term()?;
            while let Some(c @ ('+' | '-')) = self.peek() {
                self.i += 1;
                let r = self.term()?;
                if c == '+' {
                    v += r
                } else {
                    v -= r
                }
            }
            Ok(v)
        }
        fn term(&mut self) -> Result<f64, String> {
            let mut v = self.unary()?;
            while let Some(c @ ('*' | '/' | '%')) = self.peek() {
                self.i += 1;
                let r = self.unary()?;
                if c != '*' && r == 0.0 {
                    return Err("деление на ноль".into());
                }
                v = match c {
                    '*' => v * r,
                    '/' => v / r,
                    _ => v % r,
                };
            }
            Ok(v)
        }
        fn unary(&mut self) -> Result<f64, String> {
            match self.peek() {
                Some('-') => {
                    self.i += 1;
                    Ok(-self.unary()?)
                }
                Some('+') => {
                    self.i += 1;
                    self.unary()
                }
                _ => self.atom(),
            }
        }
        fn atom(&mut self) -> Result<f64, String> {
            match self.peek() {
                Some('(') => {
                    self.i += 1;
                    let v = self.expr()?;
                    if self.peek() != Some(')') {
                        return Err("ожидалась ')'".into());
                    }
                    self.i += 1;
                    Ok(v)
                }
                Some(c) if c.is_ascii_digit() || c == '.' => {
                    let st = self.i;
                    while self
                        .s
                        .get(self.i)
                        .is_some_and(|c| c.is_ascii_digit() || *c == '.')
                    {
                        self.i += 1;
                    }
                    self.s[st..self.i]
                        .iter()
                        .collect::<String>()
                        .parse()
                        .map_err(|_| "неверное число".into())
                }
                Some(c) if c.is_alphabetic() || c == '_' || c == '$' => {
                    if c == '$' {
                        self.i += 1;
                    }
                    let st = self.i;
                    while self
                        .s
                        .get(self.i)
                        .is_some_and(|c| c.is_alphanumeric() || *c == '_')
                    {
                        self.i += 1;
                    }
                    let name: String = self.s[st..self.i].iter().collect();
                    if self.peek() == Some('(') {
                        self.i += 1;
                        let mut args = vec![self.expr()?];
                        while self.peek() == Some(',') {
                            self.i += 1;
                            args.push(self.expr()?);
                        }
                        if self.peek() != Some(')') {
                            return Err("ожидалась ')'".into());
                        }
                        self.i += 1;
                        let a = args[0];
                        return match (name.as_str(), args.len()) {
                            ("min", 2) => Ok(a.min(args[1])),
                            ("max", 2) => Ok(a.max(args[1])),
                            ("abs", 1) => Ok(a.abs()),
                            ("round", 1) => Ok(a.round()),
                            ("floor", 1) => Ok(a.floor()),
                            ("ceil", 1) => Ok(a.ceil()),
                            ("sqrt", 1) => Ok(a.sqrt()),
                            _ => Err(format!("неизвестная функция {name}/{}", args.len())),
                        };
                    }
                    (self.var)(&name).ok_or_else(|| format!("неизвестная переменная '{name}'"))
                }
                other => Err(format!(
                    "неожиданный символ {:?} в выражении",
                    other.map_or("конец".to_string(), |c| c.to_string())
                )),
            }
        }
    }
    let mut p = P {
        s: src.chars().collect(),
        i: 0,
        var,
    };
    let v = p.expr()?;
    if p.peek().is_some() {
        return Err(format!("лишние символы в выражении '{src}'"));
    }
    Ok(v)
}
