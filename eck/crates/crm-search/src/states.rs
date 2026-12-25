//! The states of the default text-search parser of PostgreSQL 16, translated rule for rule from
//! `src/backend/tsearch/wparser_def.c` (`actionTPS_*`). The interpreter is `parser.rs`; the
//! licence of the original is `data/POSTGRESQL-LICENSE`.
//!
//! Portions Copyright (c) 1996-2023, PostgreSQL Global Development Group
//! Portions Copyright (c) 1994, The Regents of the University of California

use super::parser::{Class, Flags, Rule, Special, Token};
use Class::*;
use Special::{FileUrl, Hyphen, Tags};
use State as S;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Base,
    InNumWord,
    InAsciiWord,
    InWord,
    InUnsignedInt,
    InSignedIntFirst,
    InSignedInt,
    InSpace,
    InUDecimalFirst,
    InUDecimal,
    InDecimalFirst,
    InDecimal,
    InVerVersion,
    InSVerVersion,
    InVersionFirst,
    InVersion,
    InMantissaFirst,
    InMantissaSign,
    InMantissa,
    InXMLEntityFirst,
    InXMLEntity,
    InXMLEntityNumFirst,
    InXMLEntityNum,
    InXMLEntityHexNumFirst,
    InXMLEntityHexNum,
    InXMLEntityEnd,
    InTagFirst,
    InXMLBegin,
    InTagCloseFirst,
    InTagName,
    InTagBeginEnd,
    InTag,
    InTagEscapeK,
    InTagEscapeKK,
    InTagBackSleshed,
    InTagEnd,
    InCommentFirst,
    InCommentLast,
    InComment,
    InCloseCommentFirst,
    InCloseCommentLast,
    InCommentEnd,
    InHostFirstDomain,
    InHostDomainSecond,
    InHostDomain,
    InPortFirst,
    InPort,
    InHostFirstAN,
    InHost,
    InEmail,
    InFileFirst,
    InFileTwiddle,
    InPathFirst,
    InPathFirstFirst,
    InPathSecond,
    InFile,
    InFileNext,
    InURLPathFirst,
    InURLPathStart,
    InURLPath,
    InFURL,
    InProtocolFirst,
    InProtocolSecond,
    InProtocolEnd,
    InHyphenAsciiWordFirst,
    InHyphenAsciiWord,
    InHyphenWordFirst,
    InHyphenWord,
    InHyphenNumWordFirst,
    InHyphenNumWord,
    InHyphenDigitLookahead,
    InParseHyphen,
    InParseHyphenHyphen,
    InHyphenWordPart,
    InHyphenAsciiWordPart,
    InHyphenNumWordPart,
    InHyphenUnsignedInt,
}

const NEXT: Flags = Flags::NEXT;
const BINGO: Flags = Flags::BINGO;
const POP: Flags = Flags::POP;
const PUSH: Flags = Flags::PUSH;
const RERUN: Flags = Flags::RERUN;
const CLEAR: Flags = Flags::CLEAR;
const MERGE: Flags = Flags::MERGE;
const CLRALL: Flags = Flags::CLRALL;

const fn r(
    class: Class,
    flags: Flags,
    to: Option<State>,
    token: Option<Token>,
    special: Special,
) -> Rule {
    Rule {
        class,
        flags,
        to,
        token,
        special,
    }
}

/// The rules of a state, tried in order.
pub fn rules(state: State) -> &'static [Rule] {
    match state {
        S::Base => {
            const {
                &[
                    r(Eof, NEXT, None, None, Special::None),
                    r(Is('<'), PUSH, Some(S::InTagFirst), None, Special::None),
                    r(Ignore, NEXT, Some(S::InSpace), None, Special::None),
                    r(AsciiLetter, NEXT, Some(S::InAsciiWord), None, Special::None),
                    r(Alpha, NEXT, Some(S::InWord), None, Special::None),
                    r(Digit, NEXT, Some(S::InUnsignedInt), None, Special::None),
                    r(
                        Is('-'),
                        PUSH,
                        Some(S::InSignedIntFirst),
                        None,
                        Special::None,
                    ),
                    r(
                        Is('+'),
                        PUSH,
                        Some(S::InSignedIntFirst),
                        None,
                        Special::None,
                    ),
                    r(
                        Is('&'),
                        PUSH,
                        Some(S::InXMLEntityFirst),
                        None,
                        Special::None,
                    ),
                    r(Is('~'), PUSH, Some(S::InFileTwiddle), None, Special::None),
                    r(Is('/'), PUSH, Some(S::InFileFirst), None, Special::None),
                    r(
                        Is('.'),
                        PUSH,
                        Some(S::InPathFirstFirst),
                        None,
                        Special::None,
                    ),
                    r(Any, NEXT, Some(S::InSpace), None, Special::None),
                ]
            }
        }
        S::InNumWord => {
            const {
                &[
                    r(
                        Eof,
                        BINGO,
                        Some(S::Base),
                        Some(Token::NumWord),
                        Special::None,
                    ),
                    r(Alnum, NEXT, Some(S::InNumWord), None, Special::None),
                    r(Special, NEXT, Some(S::InNumWord), None, Special::None),
                    r(Is('@'), PUSH, Some(S::InEmail), None, Special::None),
                    r(Is('/'), PUSH, Some(S::InFileFirst), None, Special::None),
                    r(Is('.'), PUSH, Some(S::InFileNext), None, Special::None),
                    r(
                        Is('-'),
                        PUSH,
                        Some(S::InHyphenNumWordFirst),
                        None,
                        Special::None,
                    ),
                    r(
                        Any,
                        BINGO,
                        Some(S::Base),
                        Some(Token::NumWord),
                        Special::None,
                    ),
                ]
            }
        }
        S::InAsciiWord => {
            const {
                &[
                    r(
                        Eof,
                        BINGO,
                        Some(S::Base),
                        Some(Token::AsciiWord),
                        Special::None,
                    ),
                    r(AsciiLetter, NEXT, None, None, Special::None),
                    r(
                        Is('.'),
                        PUSH,
                        Some(S::InHostFirstDomain),
                        None,
                        Special::None,
                    ),
                    r(Is('.'), PUSH, Some(S::InFileNext), None, Special::None),
                    r(Is('-'), PUSH, Some(S::InHostFirstAN), None, Special::None),
                    r(
                        Is('-'),
                        PUSH,
                        Some(S::InHyphenAsciiWordFirst),
                        None,
                        Special::None,
                    ),
                    r(Is('_'), PUSH, Some(S::InHostFirstAN), None, Special::None),
                    r(Is('@'), PUSH, Some(S::InEmail), None, Special::None),
                    r(Is(':'), PUSH, Some(S::InProtocolFirst), None, Special::None),
                    r(Is('/'), PUSH, Some(S::InFileFirst), None, Special::None),
                    r(Digit, PUSH, Some(S::InHost), None, Special::None),
                    r(Digit, NEXT, Some(S::InNumWord), None, Special::None),
                    r(Alpha, NEXT, Some(S::InWord), None, Special::None),
                    r(Special, NEXT, Some(S::InWord), None, Special::None),
                    r(
                        Any,
                        BINGO,
                        Some(S::Base),
                        Some(Token::AsciiWord),
                        Special::None,
                    ),
                ]
            }
        }
        S::InWord => {
            const {
                &[
                    r(Eof, BINGO, Some(S::Base), Some(Token::Word), Special::None),
                    r(Alpha, NEXT, None, None, Special::None),
                    r(Special, NEXT, None, None, Special::None),
                    r(Digit, NEXT, Some(S::InNumWord), None, Special::None),
                    r(
                        Is('-'),
                        PUSH,
                        Some(S::InHyphenWordFirst),
                        None,
                        Special::None,
                    ),
                    r(Any, BINGO, Some(S::Base), Some(Token::Word), Special::None),
                ]
            }
        }
        S::InUnsignedInt => {
            const {
                &[
                    r(
                        Eof,
                        BINGO,
                        Some(S::Base),
                        Some(Token::UnsignedInt),
                        Special::None,
                    ),
                    r(Digit, NEXT, None, None, Special::None),
                    r(
                        Is('.'),
                        PUSH,
                        Some(S::InHostFirstDomain),
                        None,
                        Special::None,
                    ),
                    r(Is('.'), PUSH, Some(S::InUDecimalFirst), None, Special::None),
                    r(Is('e'), PUSH, Some(S::InMantissaFirst), None, Special::None),
                    r(Is('E'), PUSH, Some(S::InMantissaFirst), None, Special::None),
                    r(Is('-'), PUSH, Some(S::InHostFirstAN), None, Special::None),
                    r(Is('_'), PUSH, Some(S::InHostFirstAN), None, Special::None),
                    r(Is('@'), PUSH, Some(S::InEmail), None, Special::None),
                    r(AsciiLetter, PUSH, Some(S::InHost), None, Special::None),
                    r(Alpha, NEXT, Some(S::InNumWord), None, Special::None),
                    r(Special, NEXT, Some(S::InNumWord), None, Special::None),
                    r(Is('/'), PUSH, Some(S::InFileFirst), None, Special::None),
                    r(
                        Any,
                        BINGO,
                        Some(S::Base),
                        Some(Token::UnsignedInt),
                        Special::None,
                    ),
                ]
            }
        }
        S::InSignedIntFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        Digit,
                        NEXT.and(CLEAR),
                        Some(S::InSignedInt),
                        None,
                        Special::None,
                    ),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InSignedInt => {
            const {
                &[
                    r(
                        Eof,
                        BINGO,
                        Some(S::Base),
                        Some(Token::SignedInt),
                        Special::None,
                    ),
                    r(Digit, NEXT, None, None, Special::None),
                    r(Is('.'), PUSH, Some(S::InDecimalFirst), None, Special::None),
                    r(Is('e'), PUSH, Some(S::InMantissaFirst), None, Special::None),
                    r(Is('E'), PUSH, Some(S::InMantissaFirst), None, Special::None),
                    r(
                        Any,
                        BINGO,
                        Some(S::Base),
                        Some(Token::SignedInt),
                        Special::None,
                    ),
                ]
            }
        }
        S::InSpace => {
            const {
                &[
                    r(Eof, BINGO, Some(S::Base), Some(Token::Space), Special::None),
                    r(
                        Is('<'),
                        BINGO,
                        Some(S::Base),
                        Some(Token::Space),
                        Special::None,
                    ),
                    r(Ignore, NEXT, None, None, Special::None),
                    r(
                        Is('-'),
                        BINGO,
                        Some(S::Base),
                        Some(Token::Space),
                        Special::None,
                    ),
                    r(
                        Is('+'),
                        BINGO,
                        Some(S::Base),
                        Some(Token::Space),
                        Special::None,
                    ),
                    r(
                        Is('&'),
                        BINGO,
                        Some(S::Base),
                        Some(Token::Space),
                        Special::None,
                    ),
                    r(
                        Is('/'),
                        BINGO,
                        Some(S::Base),
                        Some(Token::Space),
                        Special::None,
                    ),
                    r(NotAlnum, NEXT, Some(S::InSpace), None, Special::None),
                    r(Any, BINGO, Some(S::Base), Some(Token::Space), Special::None),
                ]
            }
        }
        S::InUDecimalFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Digit, CLEAR, Some(S::InUDecimal), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InUDecimal => {
            const {
                &[
                    r(
                        Eof,
                        BINGO,
                        Some(S::Base),
                        Some(Token::Decimal),
                        Special::None,
                    ),
                    r(Digit, NEXT, Some(S::InUDecimal), None, Special::None),
                    r(Is('.'), PUSH, Some(S::InVersionFirst), None, Special::None),
                    r(Is('e'), PUSH, Some(S::InMantissaFirst), None, Special::None),
                    r(Is('E'), PUSH, Some(S::InMantissaFirst), None, Special::None),
                    r(
                        Any,
                        BINGO,
                        Some(S::Base),
                        Some(Token::Decimal),
                        Special::None,
                    ),
                ]
            }
        }
        S::InDecimalFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Digit, CLEAR, Some(S::InDecimal), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InDecimal => {
            const {
                &[
                    r(
                        Eof,
                        BINGO,
                        Some(S::Base),
                        Some(Token::Decimal),
                        Special::None,
                    ),
                    r(Digit, NEXT, Some(S::InDecimal), None, Special::None),
                    r(Is('.'), PUSH, Some(S::InVerVersion), None, Special::None),
                    r(Is('e'), PUSH, Some(S::InMantissaFirst), None, Special::None),
                    r(Is('E'), PUSH, Some(S::InMantissaFirst), None, Special::None),
                    r(
                        Any,
                        BINGO,
                        Some(S::Base),
                        Some(Token::Decimal),
                        Special::None,
                    ),
                ]
            }
        }
        S::InVerVersion => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        Digit,
                        RERUN,
                        Some(S::InSVerVersion),
                        None,
                        Special::VerVersion,
                    ),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InSVerVersion => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        Digit,
                        BINGO.and(CLRALL),
                        Some(S::InUnsignedInt),
                        Some(Token::Space),
                        Special::None,
                    ),
                    r(Any, NEXT, None, None, Special::None),
                ]
            }
        }
        S::InVersionFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Digit, CLEAR, Some(S::InVersion), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InVersion => {
            const {
                &[
                    r(
                        Eof,
                        BINGO,
                        Some(S::Base),
                        Some(Token::VersionNumber),
                        Special::None,
                    ),
                    r(Digit, NEXT, Some(S::InVersion), None, Special::None),
                    r(Is('.'), PUSH, Some(S::InVersionFirst), None, Special::None),
                    r(
                        Any,
                        BINGO,
                        Some(S::Base),
                        Some(Token::VersionNumber),
                        Special::None,
                    ),
                ]
            }
        }
        S::InMantissaFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Digit, CLEAR, Some(S::InMantissa), None, Special::None),
                    r(Is('+'), NEXT, Some(S::InMantissaSign), None, Special::None),
                    r(Is('-'), NEXT, Some(S::InMantissaSign), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InMantissaSign => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Digit, CLEAR, Some(S::InMantissa), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InMantissa => {
            const {
                &[
                    r(
                        Eof,
                        BINGO,
                        Some(S::Base),
                        Some(Token::Scientific),
                        Special::None,
                    ),
                    r(Digit, NEXT, Some(S::InMantissa), None, Special::None),
                    r(
                        Any,
                        BINGO,
                        Some(S::Base),
                        Some(Token::Scientific),
                        Special::None,
                    ),
                ]
            }
        }
        S::InXMLEntityFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        Is('#'),
                        NEXT,
                        Some(S::InXMLEntityNumFirst),
                        None,
                        Special::None,
                    ),
                    r(AsciiLetter, NEXT, Some(S::InXMLEntity), None, Special::None),
                    r(Is(':'), NEXT, Some(S::InXMLEntity), None, Special::None),
                    r(Is('_'), NEXT, Some(S::InXMLEntity), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InXMLEntity => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Alnum, NEXT, Some(S::InXMLEntity), None, Special::None),
                    r(Is(':'), NEXT, Some(S::InXMLEntity), None, Special::None),
                    r(Is('_'), NEXT, Some(S::InXMLEntity), None, Special::None),
                    r(Is('.'), NEXT, Some(S::InXMLEntity), None, Special::None),
                    r(Is('-'), NEXT, Some(S::InXMLEntity), None, Special::None),
                    r(Is(';'), NEXT, Some(S::InXMLEntityEnd), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InXMLEntityNumFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        Is('x'),
                        NEXT,
                        Some(S::InXMLEntityHexNumFirst),
                        None,
                        Special::None,
                    ),
                    r(
                        Is('X'),
                        NEXT,
                        Some(S::InXMLEntityHexNumFirst),
                        None,
                        Special::None,
                    ),
                    r(Digit, NEXT, Some(S::InXMLEntityNum), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InXMLEntityNum => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Digit, NEXT, Some(S::InXMLEntityNum), None, Special::None),
                    r(Is(';'), NEXT, Some(S::InXMLEntityEnd), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InXMLEntityHexNumFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        Xdigit,
                        NEXT,
                        Some(S::InXMLEntityHexNum),
                        None,
                        Special::None,
                    ),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InXMLEntityHexNum => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        Xdigit,
                        NEXT,
                        Some(S::InXMLEntityHexNum),
                        None,
                        Special::None,
                    ),
                    r(Is(';'), NEXT, Some(S::InXMLEntityEnd), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InXMLEntityEnd => {
            const {
                &[r(
                    Any,
                    BINGO.and(CLEAR),
                    Some(S::Base),
                    Some(Token::XmlEntity),
                    Special::None,
                )]
            }
        }
        S::InTagFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Is('/'), PUSH, Some(S::InTagCloseFirst), None, Special::None),
                    r(Is('!'), PUSH, Some(S::InCommentFirst), None, Special::None),
                    r(Is('?'), PUSH, Some(S::InXMLBegin), None, Special::None),
                    r(AsciiLetter, PUSH, Some(S::InTagName), None, Special::None),
                    r(Is(':'), PUSH, Some(S::InTagName), None, Special::None),
                    r(Is('_'), PUSH, Some(S::InTagName), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InXMLBegin => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Is('x'), NEXT, Some(S::InTag), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InTagCloseFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(AsciiLetter, NEXT, Some(S::InTagName), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InTagName => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Is('/'), NEXT, Some(S::InTagBeginEnd), None, Special::None),
                    r(Is('>'), NEXT, Some(S::InTagEnd), None, Tags),
                    r(Space, NEXT, Some(S::InTag), None, Tags),
                    r(Alnum, NEXT, None, None, Special::None),
                    r(Is(':'), NEXT, None, None, Special::None),
                    r(Is('_'), NEXT, None, None, Special::None),
                    r(Is('.'), NEXT, None, None, Special::None),
                    r(Is('-'), NEXT, None, None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InTagBeginEnd => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Is('>'), NEXT, Some(S::InTagEnd), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InTag => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Is('>'), NEXT, Some(S::InTagEnd), None, Tags),
                    r(Is('\''), NEXT, Some(S::InTagEscapeK), None, Special::None),
                    r(Is('"'), NEXT, Some(S::InTagEscapeKK), None, Special::None),
                    r(AsciiLetter, NEXT, None, None, Special::None),
                    r(Digit, NEXT, None, None, Special::None),
                    r(Is('='), NEXT, None, None, Special::None),
                    r(Is('-'), NEXT, None, None, Special::None),
                    r(Is('_'), NEXT, None, None, Special::None),
                    r(Is('#'), NEXT, None, None, Special::None),
                    r(Is('/'), NEXT, None, None, Special::None),
                    r(Is(':'), NEXT, None, None, Special::None),
                    r(Is('.'), NEXT, None, None, Special::None),
                    r(Is('&'), NEXT, None, None, Special::None),
                    r(Is('?'), NEXT, None, None, Special::None),
                    r(Is('%'), NEXT, None, None, Special::None),
                    r(Is('~'), NEXT, None, None, Special::None),
                    r(Space, NEXT, None, None, Tags),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InTagEscapeK => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        Is('\\'),
                        PUSH,
                        Some(S::InTagBackSleshed),
                        None,
                        Special::None,
                    ),
                    r(Is('\''), NEXT, Some(S::InTag), None, Special::None),
                    r(Any, NEXT, Some(S::InTagEscapeK), None, Special::None),
                ]
            }
        }
        S::InTagEscapeKK => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        Is('\\'),
                        PUSH,
                        Some(S::InTagBackSleshed),
                        None,
                        Special::None,
                    ),
                    r(Is('"'), NEXT, Some(S::InTag), None, Special::None),
                    r(Any, NEXT, Some(S::InTagEscapeKK), None, Special::None),
                ]
            }
        }
        S::InTagBackSleshed => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Any, MERGE, None, None, Special::None),
                ]
            }
        }
        S::InTagEnd => {
            const {
                &[r(
                    Any,
                    BINGO.and(CLRALL),
                    Some(S::Base),
                    Some(Token::Tag),
                    Special::None,
                )]
            }
        }
        S::InCommentFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Is('-'), NEXT, Some(S::InCommentLast), None, Special::None),
                    r(Is('D'), NEXT, Some(S::InTag), None, Special::None),
                    r(Is('d'), NEXT, Some(S::InTag), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InCommentLast => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Is('-'), NEXT, Some(S::InComment), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InComment => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        Is('-'),
                        NEXT,
                        Some(S::InCloseCommentFirst),
                        None,
                        Special::None,
                    ),
                    r(Any, NEXT, None, None, Special::None),
                ]
            }
        }
        S::InCloseCommentFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        Is('-'),
                        NEXT,
                        Some(S::InCloseCommentLast),
                        None,
                        Special::None,
                    ),
                    r(Any, NEXT, Some(S::InComment), None, Special::None),
                ]
            }
        }
        S::InCloseCommentLast => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Is('-'), NEXT, None, None, Special::None),
                    r(Is('>'), NEXT, Some(S::InCommentEnd), None, Special::None),
                    r(Any, NEXT, Some(S::InComment), None, Special::None),
                ]
            }
        }
        S::InCommentEnd => {
            const {
                &[r(
                    Any,
                    BINGO.and(CLRALL),
                    Some(S::Base),
                    Some(Token::Tag),
                    Special::None,
                )]
            }
        }
        S::InHostFirstDomain => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        AsciiLetter,
                        NEXT,
                        Some(S::InHostDomainSecond),
                        None,
                        Special::None,
                    ),
                    r(Digit, NEXT, Some(S::InHost), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InHostDomainSecond => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        AsciiLetter,
                        NEXT,
                        Some(S::InHostDomain),
                        None,
                        Special::None,
                    ),
                    r(Digit, PUSH, Some(S::InHost), None, Special::None),
                    r(Is('-'), PUSH, Some(S::InHostFirstAN), None, Special::None),
                    r(Is('_'), PUSH, Some(S::InHostFirstAN), None, Special::None),
                    r(
                        Is('.'),
                        PUSH,
                        Some(S::InHostFirstDomain),
                        None,
                        Special::None,
                    ),
                    r(Is('@'), PUSH, Some(S::InEmail), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InHostDomain => {
            const {
                &[
                    r(
                        Eof,
                        BINGO.and(CLRALL),
                        Some(S::Base),
                        Some(Token::Host),
                        Special::None,
                    ),
                    r(
                        AsciiLetter,
                        NEXT,
                        Some(S::InHostDomain),
                        None,
                        Special::None,
                    ),
                    r(Digit, PUSH, Some(S::InHost), None, Special::None),
                    r(Is(':'), PUSH, Some(S::InPortFirst), None, Special::None),
                    r(Is('-'), PUSH, Some(S::InHostFirstAN), None, Special::None),
                    r(Is('_'), PUSH, Some(S::InHostFirstAN), None, Special::None),
                    r(
                        Is('.'),
                        PUSH,
                        Some(S::InHostFirstDomain),
                        None,
                        Special::None,
                    ),
                    r(Is('@'), PUSH, Some(S::InEmail), None, Special::None),
                    r(Digit, POP, None, None, Special::None),
                    r(
                        StopHost,
                        BINGO.and(CLRALL),
                        Some(S::InURLPathStart),
                        Some(Token::Host),
                        Special::None,
                    ),
                    r(Is('/'), PUSH, Some(S::InFURL), None, Special::None),
                    r(
                        Any,
                        BINGO.and(CLRALL),
                        Some(S::Base),
                        Some(Token::Host),
                        Special::None,
                    ),
                ]
            }
        }
        S::InPortFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Digit, NEXT, Some(S::InPort), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InPort => {
            const {
                &[
                    r(
                        Eof,
                        BINGO.and(CLRALL),
                        Some(S::Base),
                        Some(Token::Host),
                        Special::None,
                    ),
                    r(Digit, NEXT, Some(S::InPort), None, Special::None),
                    r(
                        StopHost,
                        BINGO.and(CLRALL),
                        Some(S::InURLPathStart),
                        Some(Token::Host),
                        Special::None,
                    ),
                    r(Is('/'), PUSH, Some(S::InFURL), None, Special::None),
                    r(
                        Any,
                        BINGO.and(CLRALL),
                        Some(S::Base),
                        Some(Token::Host),
                        Special::None,
                    ),
                ]
            }
        }
        S::InHostFirstAN => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Digit, NEXT, Some(S::InHost), None, Special::None),
                    r(AsciiLetter, NEXT, Some(S::InHost), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InHost => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Digit, NEXT, Some(S::InHost), None, Special::None),
                    r(AsciiLetter, NEXT, Some(S::InHost), None, Special::None),
                    r(Is('@'), PUSH, Some(S::InEmail), None, Special::None),
                    r(
                        Is('.'),
                        PUSH,
                        Some(S::InHostFirstDomain),
                        None,
                        Special::None,
                    ),
                    r(Is('-'), PUSH, Some(S::InHostFirstAN), None, Special::None),
                    r(Is('_'), PUSH, Some(S::InHostFirstAN), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InEmail => {
            const {
                &[
                    r(StopHost, POP, None, None, Special::None),
                    r(
                        Host,
                        BINGO.and(CLRALL),
                        Some(S::Base),
                        Some(Token::Email),
                        Special::None,
                    ),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InFileFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(AsciiLetter, NEXT, Some(S::InFile), None, Special::None),
                    r(Digit, NEXT, Some(S::InFile), None, Special::None),
                    r(Is('.'), NEXT, Some(S::InPathFirst), None, Special::None),
                    r(Is('_'), NEXT, Some(S::InFile), None, Special::None),
                    r(Is('~'), PUSH, Some(S::InFileTwiddle), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InFileTwiddle => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(AsciiLetter, NEXT, Some(S::InFile), None, Special::None),
                    r(Digit, NEXT, Some(S::InFile), None, Special::None),
                    r(Is('_'), NEXT, Some(S::InFile), None, Special::None),
                    r(Is('/'), NEXT, Some(S::InFileFirst), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InPathFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(AsciiLetter, NEXT, Some(S::InFile), None, Special::None),
                    r(Digit, NEXT, Some(S::InFile), None, Special::None),
                    r(Is('_'), NEXT, Some(S::InFile), None, Special::None),
                    r(Is('.'), NEXT, Some(S::InPathSecond), None, Special::None),
                    r(Is('/'), NEXT, Some(S::InFileFirst), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InPathFirstFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Is('.'), NEXT, Some(S::InPathSecond), None, Special::None),
                    r(Is('/'), NEXT, Some(S::InFileFirst), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InPathSecond => {
            const {
                &[
                    r(
                        Eof,
                        BINGO.and(CLEAR),
                        Some(S::Base),
                        Some(Token::FilePath),
                        Special::None,
                    ),
                    r(
                        Is('/'),
                        NEXT.and(PUSH),
                        Some(S::InFileFirst),
                        None,
                        Special::None,
                    ),
                    r(
                        Is('/'),
                        BINGO.and(CLEAR),
                        Some(S::Base),
                        Some(Token::FilePath),
                        Special::None,
                    ),
                    r(
                        Space,
                        BINGO.and(CLEAR),
                        Some(S::Base),
                        Some(Token::FilePath),
                        Special::None,
                    ),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InFile => {
            const {
                &[
                    r(
                        Eof,
                        BINGO,
                        Some(S::Base),
                        Some(Token::FilePath),
                        Special::None,
                    ),
                    r(AsciiLetter, NEXT, Some(S::InFile), None, Special::None),
                    r(Digit, NEXT, Some(S::InFile), None, Special::None),
                    r(Is('.'), PUSH, Some(S::InFileNext), None, Special::None),
                    r(Is('_'), NEXT, Some(S::InFile), None, Special::None),
                    r(Is('-'), NEXT, Some(S::InFile), None, Special::None),
                    r(Is('/'), PUSH, Some(S::InFileFirst), None, Special::None),
                    r(
                        Any,
                        BINGO,
                        Some(S::Base),
                        Some(Token::FilePath),
                        Special::None,
                    ),
                ]
            }
        }
        S::InFileNext => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(AsciiLetter, CLEAR, Some(S::InFile), None, Special::None),
                    r(Digit, CLEAR, Some(S::InFile), None, Special::None),
                    r(Is('_'), CLEAR, Some(S::InFile), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InURLPathFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(UrlChar, NEXT, Some(S::InURLPath), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InURLPathStart => const { &[r(Any, NEXT, Some(S::InURLPath), None, Special::None)] },
        S::InURLPath => {
            const {
                &[
                    r(
                        Eof,
                        BINGO,
                        Some(S::Base),
                        Some(Token::UrlPath),
                        Special::None,
                    ),
                    r(UrlChar, NEXT, Some(S::InURLPath), None, Special::None),
                    r(
                        Any,
                        BINGO,
                        Some(S::Base),
                        Some(Token::UrlPath),
                        Special::None,
                    ),
                ]
            }
        }
        S::InFURL => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        UrlPath,
                        BINGO.and(CLRALL),
                        Some(S::Base),
                        Some(Token::Url),
                        FileUrl,
                    ),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InProtocolFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        Is('/'),
                        NEXT,
                        Some(S::InProtocolSecond),
                        None,
                        Special::None,
                    ),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InProtocolSecond => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Is('/'), NEXT, Some(S::InProtocolEnd), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InProtocolEnd => {
            const {
                &[r(
                    Any,
                    BINGO.and(CLRALL),
                    Some(S::Base),
                    Some(Token::Protocol),
                    Special::None,
                )]
            }
        }
        S::InHyphenAsciiWordFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        AsciiLetter,
                        NEXT,
                        Some(S::InHyphenAsciiWord),
                        None,
                        Special::None,
                    ),
                    r(Alpha, NEXT, Some(S::InHyphenWord), None, Special::None),
                    r(
                        Digit,
                        NEXT,
                        Some(S::InHyphenDigitLookahead),
                        None,
                        Special::None,
                    ),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InHyphenAsciiWord => {
            const {
                &[
                    r(
                        Eof,
                        BINGO.and(CLRALL),
                        Some(S::InParseHyphen),
                        Some(Token::AsciiHword),
                        Hyphen,
                    ),
                    r(
                        AsciiLetter,
                        NEXT,
                        Some(S::InHyphenAsciiWord),
                        None,
                        Special::None,
                    ),
                    r(Alpha, NEXT, Some(S::InHyphenWord), None, Special::None),
                    r(Special, NEXT, Some(S::InHyphenWord), None, Special::None),
                    r(Digit, NEXT, Some(S::InHyphenNumWord), None, Special::None),
                    r(
                        Is('-'),
                        PUSH,
                        Some(S::InHyphenAsciiWordFirst),
                        None,
                        Special::None,
                    ),
                    r(
                        Any,
                        BINGO.and(CLRALL),
                        Some(S::InParseHyphen),
                        Some(Token::AsciiHword),
                        Hyphen,
                    ),
                ]
            }
        }
        S::InHyphenWordFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Alpha, NEXT, Some(S::InHyphenWord), None, Special::None),
                    r(
                        Digit,
                        NEXT,
                        Some(S::InHyphenDigitLookahead),
                        None,
                        Special::None,
                    ),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InHyphenWord => {
            const {
                &[
                    r(
                        Eof,
                        BINGO.and(CLRALL),
                        Some(S::InParseHyphen),
                        Some(Token::Hword),
                        Hyphen,
                    ),
                    r(Alpha, NEXT, Some(S::InHyphenWord), None, Special::None),
                    r(Special, NEXT, Some(S::InHyphenWord), None, Special::None),
                    r(Digit, NEXT, Some(S::InHyphenNumWord), None, Special::None),
                    r(
                        Is('-'),
                        PUSH,
                        Some(S::InHyphenWordFirst),
                        None,
                        Special::None,
                    ),
                    r(
                        Any,
                        BINGO.and(CLRALL),
                        Some(S::InParseHyphen),
                        Some(Token::Hword),
                        Hyphen,
                    ),
                ]
            }
        }
        S::InHyphenNumWordFirst => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Alpha, NEXT, Some(S::InHyphenNumWord), None, Special::None),
                    r(
                        Digit,
                        NEXT,
                        Some(S::InHyphenDigitLookahead),
                        None,
                        Special::None,
                    ),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InHyphenNumWord => {
            const {
                &[
                    r(
                        Eof,
                        BINGO.and(CLRALL),
                        Some(S::InParseHyphen),
                        Some(Token::NumHword),
                        Hyphen,
                    ),
                    r(Alnum, NEXT, Some(S::InHyphenNumWord), None, Special::None),
                    r(Special, NEXT, Some(S::InHyphenNumWord), None, Special::None),
                    r(
                        Is('-'),
                        PUSH,
                        Some(S::InHyphenNumWordFirst),
                        None,
                        Special::None,
                    ),
                    r(
                        Any,
                        BINGO.and(CLRALL),
                        Some(S::InParseHyphen),
                        Some(Token::NumHword),
                        Hyphen,
                    ),
                ]
            }
        }
        S::InHyphenDigitLookahead => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        Digit,
                        NEXT,
                        Some(S::InHyphenDigitLookahead),
                        None,
                        Special::None,
                    ),
                    r(Alpha, NEXT, Some(S::InHyphenNumWord), None, Special::None),
                    r(Special, NEXT, Some(S::InHyphenNumWord), None, Special::None),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InParseHyphen => {
            const {
                &[
                    r(Eof, RERUN, Some(S::Base), None, Special::None),
                    r(
                        AsciiLetter,
                        NEXT,
                        Some(S::InHyphenAsciiWordPart),
                        None,
                        Special::None,
                    ),
                    r(Alpha, NEXT, Some(S::InHyphenWordPart), None, Special::None),
                    r(
                        Digit,
                        PUSH,
                        Some(S::InHyphenUnsignedInt),
                        None,
                        Special::None,
                    ),
                    r(
                        Is('-'),
                        PUSH,
                        Some(S::InParseHyphenHyphen),
                        None,
                        Special::None,
                    ),
                    r(Any, RERUN, Some(S::Base), None, Special::None),
                ]
            }
        }
        S::InParseHyphenHyphen => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(
                        Alnum,
                        BINGO.and(CLEAR),
                        Some(S::InParseHyphen),
                        Some(Token::Space),
                        Special::None,
                    ),
                    r(
                        Special,
                        BINGO.and(CLEAR),
                        Some(S::InParseHyphen),
                        Some(Token::Space),
                        Special::None,
                    ),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
        S::InHyphenWordPart => {
            const {
                &[
                    r(
                        Eof,
                        BINGO,
                        Some(S::Base),
                        Some(Token::PartHword),
                        Special::None,
                    ),
                    r(Alpha, NEXT, Some(S::InHyphenWordPart), None, Special::None),
                    r(
                        Special,
                        NEXT,
                        Some(S::InHyphenWordPart),
                        None,
                        Special::None,
                    ),
                    r(
                        Digit,
                        NEXT,
                        Some(S::InHyphenNumWordPart),
                        None,
                        Special::None,
                    ),
                    r(
                        Any,
                        BINGO,
                        Some(S::InParseHyphen),
                        Some(Token::PartHword),
                        Special::None,
                    ),
                ]
            }
        }
        S::InHyphenAsciiWordPart => {
            const {
                &[
                    r(
                        Eof,
                        BINGO,
                        Some(S::Base),
                        Some(Token::AsciiPartHword),
                        Special::None,
                    ),
                    r(
                        AsciiLetter,
                        NEXT,
                        Some(S::InHyphenAsciiWordPart),
                        None,
                        Special::None,
                    ),
                    r(Alpha, NEXT, Some(S::InHyphenWordPart), None, Special::None),
                    r(
                        Special,
                        NEXT,
                        Some(S::InHyphenWordPart),
                        None,
                        Special::None,
                    ),
                    r(
                        Digit,
                        NEXT,
                        Some(S::InHyphenNumWordPart),
                        None,
                        Special::None,
                    ),
                    r(
                        Any,
                        BINGO,
                        Some(S::InParseHyphen),
                        Some(Token::AsciiPartHword),
                        Special::None,
                    ),
                ]
            }
        }
        S::InHyphenNumWordPart => {
            const {
                &[
                    r(
                        Eof,
                        BINGO,
                        Some(S::Base),
                        Some(Token::NumPartHword),
                        Special::None,
                    ),
                    r(
                        Alnum,
                        NEXT,
                        Some(S::InHyphenNumWordPart),
                        None,
                        Special::None,
                    ),
                    r(
                        Special,
                        NEXT,
                        Some(S::InHyphenNumWordPart),
                        None,
                        Special::None,
                    ),
                    r(
                        Any,
                        BINGO,
                        Some(S::InParseHyphen),
                        Some(Token::NumPartHword),
                        Special::None,
                    ),
                ]
            }
        }
        S::InHyphenUnsignedInt => {
            const {
                &[
                    r(Eof, POP, None, None, Special::None),
                    r(Digit, NEXT, None, None, Special::None),
                    r(
                        Alpha,
                        CLEAR,
                        Some(S::InHyphenNumWordPart),
                        None,
                        Special::None,
                    ),
                    r(
                        Special,
                        CLEAR,
                        Some(S::InHyphenNumWordPart),
                        None,
                        Special::None,
                    ),
                    r(Any, POP, None, None, Special::None),
                ]
            }
        }
    }
}
