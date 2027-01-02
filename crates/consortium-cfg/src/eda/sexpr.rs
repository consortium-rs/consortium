// Copyright 2026-2027 Ethan Wu
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0

//! KiCad atoms are literal: Scheme readers like lexpr interpret numbers,
//! losing the spelling of unquoted pin numbers such as 001.

use std::{fmt, iter::Peekable, str::Chars};

#[derive(Debug)]
pub struct Node {
    pub line: usize,
    value: Value,
}

#[derive(Debug)]
enum Value {
    Atom(String),
    Quoted(String),
    List(Vec<Node>),
}

impl Node {
    fn items(&self) -> &[Self] {
        match &self.value {
            Value::List(items) => items,
            _ => &[],
        }
    }
    fn text(&self) -> Option<&str> {
        match &self.value {
            Value::Atom(s) | Value::Quoted(s) => Some(s),
            _ => None,
        }
    }
    pub fn tag(&self) -> Option<&str> {
        self.items().first()?.text()
    }
    pub fn children<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Self> {
        self.items().iter().filter(move |n| n.tag() == Some(name))
    }
    pub fn child(&self, name: &str) -> Option<&Self> {
        self.items().iter().find(|n| n.tag() == Some(name))
    }
    pub fn last(&self) -> Option<&str> {
        self.items().get(1..)?.last()?.text()
    }
    pub fn field(&self, name: &str) -> Option<&str> {
        self.child(name)?.last()
    }
}

impl fmt::Display for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.value {
            Value::Atom(s) => f.write_str(s),
            Value::Quoted(s) => {
                f.write_str("\"")?;
                for c in s.chars() {
                    match c {
                        '"' => f.write_str("\\\"")?,
                        '\\' => f.write_str("\\\\")?,
                        '\n' => f.write_str("\\n")?,
                        '\r' => f.write_str("\\r")?,
                        '\t' => f.write_str("\\t")?,
                        _ => write!(f, "{c}")?,
                    }
                }
                f.write_str("\"")
            }
            Value::List(nodes) => {
                f.write_str("(")?;
                for (i, n) in nodes.iter().enumerate() {
                    if i > 0 {
                        f.write_str(" ")?;
                    }
                    write!(f, "{n}")?;
                }
                f.write_str(")")
            }
        }
    }
}

struct Reader<'a> {
    chars: Peekable<Chars<'a>>,
    line: usize,
}
type Error = (usize, &'static str);

pub fn parse(src: &str) -> Result<Node, Error> {
    let mut r = Reader {
        chars: src.chars().peekable(),
        line: 1,
    };
    let node = r.node(0)?;
    if r.peek().is_some() {
        return Err((r.line, "unexpected trailing input"));
    }
    Ok(node)
}

impl Reader<'_> {
    fn next(&mut self) -> Option<char> {
        let c = self.chars.next()?;
        if c == '\n' {
            self.line += 1;
        }
        Some(c)
    }
    fn peek(&mut self) -> Option<char> {
        while self.chars.peek().is_some_and(|c| c.is_whitespace()) {
            self.next();
        }
        self.chars.peek().copied()
    }
    fn node(&mut self, depth: usize) -> Result<Node, Error> {
        if depth > 128 {
            return Err((self.line, "nesting limit exceeded"));
        }
        self.peek();
        let line = self.line;
        let value = match self.next().ok_or((line, "unexpected end of input"))? {
            '(' => {
                let mut items = Vec::new();
                while self.peek() != Some(')') {
                    items.push(self.node(depth + 1)?);
                }
                self.next();
                Value::List(items)
            }
            ')' => return Err((line, "unexpected closing parenthesis")),
            '"' => {
                let mut s = String::new();
                loop {
                    match self.next() {
                        None => return Err((line, "unterminated string")),
                        Some('"') => break,
                        Some('\\') => {
                            s.push(match self.next().ok_or((self.line, "unfinished escape"))? {
                                'n' => '\n',
                                'r' => '\r',
                                't' => '\t',
                                c => c,
                            })
                        }
                        Some(c) => s.push(c),
                    }
                }
                Value::Quoted(s)
            }
            c => {
                let mut s = c.to_string();
                while let Some(c) = self
                    .chars
                    .next_if(|c| !c.is_whitespace() && !matches!(c, '(' | ')' | '"'))
                {
                    s.push(c);
                }
                Value::Atom(s)
            }
        };
        Ok(Node { line, value })
    }
}

#[test]
fn round_trip() {
    for src in [
        include_str!("../../tests/eda/rich.net"),
        r#"(001 "a\"b\\c\n")"#,
    ] {
        let written = parse(src).unwrap().to_string();
        assert_eq!(parse(&written).unwrap().to_string(), written);
    }
    for src in ["(a\n(", "(a)\n)", "(a\n\"b"] {
        assert_eq!(parse(src).unwrap_err().0, 2);
    }
}
