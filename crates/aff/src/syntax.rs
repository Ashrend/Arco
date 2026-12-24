use crate::{Diagnostic, DiagnosticKind, SourcePosition};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TokenKind {
    Word,
    Integer,
    Float,
    Symbol(char),
    End,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Token<'source> {
    pub kind: TokenKind,
    pub text: &'source str,
    pub position: SourcePosition,
}

pub(crate) struct EventSyntax<'source> {
    pub name: Option<Token<'source>>,
    pub opening: Token<'source>,
    pub arguments: Vec<Token<'source>>,
    pub children: Option<EventList>,
    pub block: Option<EventList>,
}

impl EventSyntax<'_> {
    pub fn position(&self) -> SourcePosition {
        self.name.unwrap_or(self.opening).position
    }
}

pub(crate) struct EventList {
    pub position: SourcePosition,
    pub items: Vec<usize>,
}

#[derive(Default)]
pub(crate) struct Document<'source> {
    pub roots: Vec<usize>,
    pub events: Vec<EventSyntax<'source>>,
    pub visits: Vec<Visit>,
}

#[derive(Clone, Copy)]
pub(crate) enum Visit {
    Arguments(usize),
    Event(usize),
}

pub(crate) fn parse<'source>(
    source: &'source str,
    line: usize,
    extended: bool,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Document<'source>> {
    let mut lexical = Vec::new();
    let mut grammatical = Vec::new();
    let tokens = lex(source, line, extended, &mut lexical);
    let parser = Parser {
        tokens: &tokens,
        index: 0,
        document: Document::default(),
        steps: vec![Step::Body(None)],
        diagnostics: &mut grammatical,
    };
    let parsed = match parser.parse() {
        Ok(document) => Some(document),
        Err(error) => {
            grammatical.push(error);
            None
        }
    };
    let mut grammatical = grammatical.into_iter().peekable();
    for diagnostic in lexical {
        while grammatical
            .peek()
            .is_some_and(|next| next.position < diagnostic.position)
        {
            diagnostics.extend(grammatical.next());
        }
        diagnostics.push(diagnostic);
    }
    diagnostics.extend(grammatical);
    parsed
}

fn lex<'source>(
    mut source: &'source str,
    line: usize,
    extended: bool,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<Token<'source>> {
    let mut tokens = Vec::new();
    let mut position = SourcePosition { line, column: 1 };
    while let Some(character) = source.chars().next() {
        if character.is_whitespace() {
            source = &source[character.len_utf8()..];
            if character == '\n' {
                position.line += 1;
                position.column = 1;
            } else {
                position.column += 1;
            }
            continue;
        }
        let (kind, length) = if character.is_ascii_alphabetic() {
            let length = source
                .bytes()
                .take_while(|byte| {
                    byte.is_ascii_alphanumeric() || *byte == b'_' || (extended && *byte == b'.')
                })
                .count();
            (TokenKind::Word, length)
        } else if let Some(number) = recognize_number(source.as_bytes()) {
            number
        } else if "()[]{},;".contains(character) {
            (TokenKind::Symbol(character), 1)
        } else {
            // A consumed minus sign has already entered the numeric lexer rule.
            let length = if character == '-' {
                1 + source[1..].chars().next().map_or(0, char::len_utf8)
            } else {
                character.len_utf8()
            };
            let (unrecognized, remainder) = source.split_at(length);
            diagnostics.push(Diagnostic::error(
                DiagnosticKind::UnrecognizedToken,
                position,
                format!("unrecognized AFF token {unrecognized:?}"),
            ));
            source = remainder;
            if unrecognized.ends_with('\n') {
                position.line += 1;
                position.column = 1;
            } else {
                position.column += unrecognized.chars().count();
            }
            continue;
        };
        let (text, remainder) = source.split_at(length);
        tokens.push(Token {
            kind,
            text,
            position,
        });
        source = remainder;
        position.column += length;
    }
    tokens.push(Token {
        kind: TokenKind::End,
        text: "",
        position,
    });
    tokens
}

fn recognize_number(bytes: &[u8]) -> Option<(TokenKind, usize)> {
    let start = usize::from(bytes.first() == Some(&b'-'));
    let whole = match bytes.get(start)? {
        b'0' => start + 1,
        b'1'..=b'9' => {
            start
                + bytes[start..]
                    .iter()
                    .take_while(|b| b.is_ascii_digit())
                    .count()
        }
        _ => return None,
    };
    if bytes.get(whole) == Some(&b'.') {
        let places = bytes[whole + 1..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if places > 0 {
            return Some((TokenKind::Float, whole + places + 1));
        }
    }
    Some((TokenKind::Integer, whole))
}

enum Step {
    Body(Option<usize>),
    Children { parent: usize, after_item: bool },
    Block(usize),
    Exit(usize),
    Semicolon { inside_block: bool },
}

enum EventTarget {
    Body(Option<usize>),
    Children(usize),
}

struct Parser<'tokens, 'source> {
    tokens: &'tokens [Token<'source>],
    index: usize,
    document: Document<'source>,
    steps: Vec<Step>,
    diagnostics: &'tokens mut Vec<Diagnostic>,
}

impl<'source> Parser<'_, 'source> {
    fn parse(mut self) -> Result<Document<'source>, Diagnostic> {
        while let Some(step) = self.steps.pop() {
            match step {
                Step::Body(parent) => {
                    if (parent.is_none() && self.peek().kind == TokenKind::End)
                        || (parent.is_some() && self.symbol('}').is_some())
                    {
                        continue;
                    }
                    self.steps.push(Step::Body(parent));
                    self.steps.push(Step::Semicolon {
                        inside_block: parent.is_some(),
                    });
                    self.event(EventTarget::Body(parent))?;
                }
                Step::Children { parent, after_item } => {
                    if self.symbol(']').is_some() {
                        continue;
                    }
                    if after_item {
                        self.require_symbol(',')?;
                    }
                    self.steps.push(Step::Children {
                        parent,
                        after_item: true,
                    });
                    self.event(EventTarget::Children(parent))?;
                }
                Step::Block(parent) => {
                    if let Some(opening) = self.symbol('{') {
                        self.document.events[parent].block = Some(EventList {
                            position: opening.position,
                            items: Vec::new(),
                        });
                        self.steps.push(Step::Body(Some(parent)));
                    }
                }
                Step::Exit(index) => self.document.visits.push(Visit::Event(index)),
                Step::Semicolon { inside_block } => self.semicolon(inside_block)?,
            }
        }
        Ok(self.document)
    }

    fn event(&mut self, target: EventTarget) -> Result<(), Diagnostic> {
        let name = (self.peek().kind == TokenKind::Word).then(|| self.take());
        let opening = self.require_symbol('(')?;
        let mut arguments = Vec::new();
        if self.symbol(')').is_none() {
            loop {
                let argument = self.peek();
                if !matches!(
                    argument.kind,
                    TokenKind::Word | TokenKind::Integer | TokenKind::Float
                ) {
                    return Err(self.expected("an AFF value"));
                }
                arguments.push(self.take());
                if self.symbol(',').is_none() {
                    self.require_symbol(')')?;
                    break;
                }
            }
        }
        let index = self.document.events.len();
        self.document.visits.push(Visit::Arguments(index));
        let children = self.symbol('[').map(|opening| EventList {
            position: opening.position,
            items: Vec::new(),
        });
        self.steps.push(Step::Exit(index));
        self.steps.push(Step::Block(index));
        if children.is_some() {
            self.steps.push(Step::Children {
                parent: index,
                after_item: false,
            });
        }
        self.document.events.push(EventSyntax {
            name,
            opening,
            arguments,
            children,
            block: None,
        });
        match target {
            EventTarget::Body(None) => self.document.roots.push(index),
            EventTarget::Body(Some(parent)) => self.document.events[parent]
                .block
                .as_mut()
                .expect("the block is created before its contents")
                .items
                .push(index),
            EventTarget::Children(parent) => self.document.events[parent]
                .children
                .as_mut()
                .expect("the child list is created before its contents")
                .items
                .push(index),
        }
        Ok(())
    }

    fn peek(&self) -> Token<'source> {
        self.tokens[self.index]
    }

    fn semicolon(&mut self, inside_block: bool) -> Result<(), Diagnostic> {
        if self.symbol(';').is_some() {
            return Ok(());
        }
        let current = self.peek();
        let followed_by_semicolon = self
            .tokens
            .get(self.index + 1)
            .is_some_and(|next| next.kind == TokenKind::Symbol(';'));
        if followed_by_semicolon {
            self.diagnostics.push(Diagnostic::error(
                DiagnosticKind::UnexpectedToken,
                current.position,
                format!("unexpected token {:?} before ';'", current.text),
            ));
            self.index += 2;
            return Ok(());
        }
        let starts_next_item = matches!(current.kind, TokenKind::Word | TokenKind::Symbol('('));
        let ends_body = current.kind
            == if inside_block {
                TokenKind::Symbol('}')
            } else {
                TokenKind::End
            };
        if starts_next_item || ends_body {
            // A missing separator is recoverable when the next token belongs to the body.
            self.diagnostics.push(Diagnostic::error(
                DiagnosticKind::UnexpectedToken,
                current.position,
                "missing ';' after AFF event",
            ));
            return Ok(());
        }
        Err(self.expected("';'"))
    }

    fn take(&mut self) -> Token<'source> {
        let token = self.peek();
        self.index += 1;
        token
    }

    fn symbol(&mut self, symbol: char) -> Option<Token<'source>> {
        (self.peek().kind == TokenKind::Symbol(symbol)).then(|| self.take())
    }

    fn require_symbol(&mut self, symbol: char) -> Result<Token<'source>, Diagnostic> {
        self.symbol(symbol)
            .ok_or_else(|| self.expected(&format!("'{symbol}'")))
    }

    fn expected(&self, expected: &str) -> Diagnostic {
        let token = self.peek();
        let found = if token.kind == TokenKind::End {
            "end of file"
        } else {
            token.text
        };
        Diagnostic::error(
            DiagnosticKind::UnexpectedToken,
            token.position,
            format!("expected {expected}, found {found}"),
        )
    }
}
