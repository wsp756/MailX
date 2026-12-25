//! Best-effort decoding of metadata fetched without message bodies.

use base64::Engine;
use chrono::{DateTime, FixedOffset, NaiveDate, TimeZone, Utc};
use mail_parser::decoders::charsets::map::charset_decoder;
use mail_parser::{Address, MessageParser};

use crate::imap::RemoteHeader;
use crate::mail::category::{ClassificationInput, classify_message};
use crate::mail::{MailAddress, MailCategory};

/// Parsed metadata before the storage layer assigns its local message identity.
/// Deliberately not Debug: headers must never enter diagnostic output.
#[derive(Clone)]
pub(crate) struct MessageRecord {
    pub uid: u32,
    pub message_id_header: Option<String>,
    /// Additional identity supplied by the endpoint's compatibility policy.
    pub original_message_id: Option<String>,
    pub sent_identity_policy: &'static str,
    /// First In-Reply-To identifier, without angle brackets.
    pub in_reply_to: Option<String>,
    /// References identifiers, space separated and without angle brackets.
    pub references_header: Option<String>,
    pub subject: String,
    pub from_name: Option<String>,
    pub from_address: String,
    pub to_addresses: Vec<MailAddress>,
    pub cc_addresses: Vec<MailAddress>,
    pub reply_to_addresses: Vec<MailAddress>,
    pub received_at: String,
    pub sent_at: Option<String>,
    pub size: Option<u32>,
    pub is_read: bool,
    pub is_flagged: bool,
    pub flags: Vec<String>,
    pub has_attachment: bool,
    pub detected_category: MailCategory,
    pub is_code_candidate: bool,
    pub list_unsubscribe: Option<String>,
}

/// Malformed or absent fields degrade independently; no message rejects a batch.
pub(crate) fn parse_header(
    remote: &RemoteHeader,
    sync_time: DateTime<Utc>,
    compatibility: &dyn crate::mail::compatibility::ProviderCompatibility,
) -> MessageRecord {
    let parsed = MessageParser::default().parse_headers(&remote.header);
    let from = addresses(parsed.as_ref().and_then(|message| message.from()))
        .into_iter()
        .next();
    let sent_at = parsed
        .as_ref()
        .and_then(|message| message.date())
        .and_then(header_date);
    let received_at = remote
        .internal_date
        .map(|date| date.with_timezone(&Utc))
        .or(sent_at)
        .unwrap_or(sync_time);
    // mail-parser decodes each RFC 2047 encoded-word independently. Some
    // senders (notably JavaMail-based OA systems) split a single multi-byte
    // UTF-8 character across adjacent words; decoding them separately turns
    // each fragment into U+FFFD. Decode from the raw header with adjacent-word
    // byte coalescing, and fall back to mail-parser for anything unusual.
    let coalesced = decode_subject(&remote.header);
    let parser_subject = parsed
        .as_ref()
        .and_then(|message| message.subject())
        .map(str::to_owned);
    // Prefer whichever decoding has fewer replacement characters: coalescing
    // repairs split multi-byte words but must never make a subject worse than
    // the library's own best effort.
    let subject = match (coalesced, parser_subject) {
        (Some(a), Some(b)) => {
            if a.matches('\u{fffd}').count() <= b.matches('\u{fffd}').count() {
                a
            } else {
                b
            }
        }
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => String::new(),
    };
    let from_name = from.as_ref().and_then(|address| address.name.clone());
    let from_address = from.map(|address| address.address).unwrap_or_default();
    let in_reply_to = parsed
        .as_ref()
        .and_then(|message| thread_ids(message.in_reply_to()).into_iter().next());
    let list_unsubscribe_stored = parsed
        .as_ref()
        .and_then(crate::mail::unsubscribe::extract_list_unsubscribe);
    let list_unsubscribe = parsed
        .as_ref()
        .and_then(|message| header_text(message, "List-Unsubscribe"));
    let list_id = parsed
        .as_ref()
        .and_then(|message| header_text(message, "List-Id"));
    let precedence = parsed
        .as_ref()
        .and_then(|message| header_text(message, "Precedence"));
    let auto_submitted = parsed
        .as_ref()
        .and_then(|message| header_text(message, "Auto-Submitted"));
    let auto_response_suppress = parsed
        .as_ref()
        .and_then(|message| header_text(message, "X-Auto-Response-Suppress"));
    let (detected_category, is_code_candidate) = classify_message(ClassificationInput {
        from_address: &from_address,
        from_name: from_name.as_deref(),
        subject: &subject,
        list_unsubscribe: list_unsubscribe.as_deref(),
        list_id: list_id.as_deref(),
        precedence: precedence.as_deref(),
        auto_submitted: auto_submitted.as_deref(),
        auto_response_suppress: auto_response_suppress.as_deref(),
        in_reply_to_present: in_reply_to.is_some(),
    });
    MessageRecord {
        uid: remote.uid,
        original_message_id: parsed
            .as_ref()
            .and_then(|message| compatibility.original_message_id(message)),
        sent_identity_policy: compatibility.policy_key(),
        in_reply_to,
        references_header: parsed
            .as_ref()
            .map(|message| thread_ids(message.references()).join(" "))
            .filter(|joined| !joined.is_empty()),
        message_id_header: parsed
            .as_ref()
            .and_then(|message| message.message_id())
            .map(str::to_owned),
        subject,
        from_name,
        from_address,
        to_addresses: parsed
            .as_ref()
            .map(|message| collect_addresses(message.all_to()))
            .unwrap_or_default(),
        cc_addresses: parsed
            .as_ref()
            .map(|message| collect_addresses(message.all_cc()))
            .unwrap_or_default(),
        reply_to_addresses: parsed
            .as_ref()
            .map(|message| {
                collect_addresses(
                    message
                        .header_values(mail_parser::HeaderName::ReplyTo)
                        .filter_map(|value| value.as_address()),
                )
            })
            .unwrap_or_default(),
        received_at: utc_string(received_at),
        sent_at: sent_at.map(utc_string),
        size: remote.size,
        is_read: remote
            .flags
            .iter()
            .any(|flag| flag.eq_ignore_ascii_case("\\Seen")),
        is_flagged: remote
            .flags
            .iter()
            .any(|flag| flag.eq_ignore_ascii_case("\\Flagged")),
        flags: remote.flags.clone(),
        has_attachment: parsed.as_ref().is_some_and(looks_like_attachment),
        detected_category,
        is_code_candidate,
        list_unsubscribe: list_unsubscribe_stored,
    }
}

/// Decode a `Subject` header from its raw bytes, coalescing adjacent RFC 2047
/// encoded-words before charset decoding. RFC 2047 allows a multi-byte character
/// to be split across consecutive words; decoding each word on its own (as
/// mail-parser does) replaces every fragment with U+FFFD. Senders that fold a
/// long UTF-8 subject mid-character otherwise produce `◆◆◆` in the UI.
fn decode_subject(raw: &[u8]) -> Option<String> {
    let value = raw_header_value(raw, b"Subject")?;

    #[derive(Clone)]
    enum Piece<'a> {
        Encoded { charset: &'a [u8], bytes: Vec<u8> },
        Literal(&'a [u8]),
    }

    fn decode_bytes(charset: &[u8], bytes: &[u8]) -> String {
        if let Some(decoder) = charset_decoder(charset) {
            decoder(bytes)
        } else {
            // mail-parser has no decoder for utf-8; decode it directly so a
            // coalesced multi-byte sequence becomes one character, not several
            // replacement characters.
            String::from_utf8_lossy(bytes).into_owned()
        }
    }

    fn decode_qp(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len());
        let mut i = 0;
        while i < data.len() {
            match data[i] {
                b'=' if i + 2 < data.len() => {
                    let hex = |c: u8| -> Option<u8> {
                        match c {
                            b'0'..=b'9' => Some(c - b'0'),
                            b'A'..=b'F' => Some(c - b'A' + 10),
                            b'a'..=b'f' => Some(c - b'a' + 10),
                            _ => None,
                        }
                    };
                    if let (Some(hi), Some(lo)) = (hex(data[i + 1]), hex(data[i + 2])) {
                        out.push(hi << 4 | lo);
                        i += 3;
                    } else {
                        out.push(data[i]);
                        i += 1;
                    }
                }
                b'_' => {
                    out.push(b' ');
                    i += 1;
                }
                b => {
                    out.push(b);
                    i += 1;
                }
            }
        }
        out
    }

    // Scan the header value into encoded-words and literal runs.
    let mut pieces: Vec<Piece<'_>> = Vec::new();
    let mut literal_start = 0usize;
    let mut i = 0usize;
    while i + 1 < value.len() {
        if value[i] == b'=' && value[i + 1] == b'?' {
            if let Some((end, charset, encoding, data)) = parse_encoded_word(&value, i) {
                if literal_start < i {
                    let run = &value[literal_start..i];
                    if !run.iter().all(|b| b.is_ascii_whitespace()) {
                        pieces.push(Piece::Literal(run));
                    }
                }
                let bytes = match encoding {
                    b'B' | b'b' => {
                        // RFC 2047 words may be folded inside their payload;
                        // strip whitespace before base64 decoding.
                        let compact: Vec<u8> = data
                            .iter()
                            .copied()
                            .filter(|b| !b.is_ascii_whitespace())
                            .collect();
                        base64::engine::general_purpose::STANDARD
                            .decode(compact)
                            .unwrap_or_default()
                    }
                    b'Q' | b'q' => decode_qp(data),
                    _ => Vec::new(),
                };
                pieces.push(Piece::Encoded { charset, bytes });
                i = end;
                literal_start = end;
                continue;
            }
        }
        i += 1;
    }
    if literal_start < value.len() {
        let run = &value[literal_start..];
        if !run.iter().all(|b| b.is_ascii_whitespace()) {
            pieces.push(Piece::Literal(run));
        }
    }
    if pieces.is_empty() {
        return None;
    }

    // Coalesce consecutive Encoded pieces that share a charset: concatenate
    // their decoded bytes, then run the charset decoder exactly once.
    let mut out = String::new();
    let mut idx = 0;
    while idx < pieces.len() {
        match &pieces[idx] {
            Piece::Literal(bytes) => {
                out.push_str(&String::from_utf8_lossy(bytes));
                idx += 1;
            }
            Piece::Encoded { charset, .. } => {
                let charset = *charset;
                let mut merged = Vec::new();
                while idx < pieces.len() {
                    match &pieces[idx] {
                        Piece::Encoded { charset: c, bytes } if *c == charset => {
                            merged.extend_from_slice(bytes);
                            idx += 1;
                        }
                        _ => break,
                    }
                }
                out.push_str(&decode_bytes(charset, &merged));
            }
        }
    }
    Some(out)
}

/// Return the (unfolded) raw value bytes of a header field.
fn raw_header_value(raw: &[u8], name: &[u8]) -> Option<Vec<u8>> {
    let mut collected: Option<Vec<u8>> = None;
    for line in raw.split(|b| *b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            break;
        }
        if line.first() == Some(&b' ') || line.first() == Some(&b'\t') {
            if let Some(value) = collected.as_mut() {
                value.push(b' ');
                value.extend_from_slice(line);
            }
            continue;
        }
        let mut parts = line.splitn(2, |b| *b == b':');
        let field = parts.next().unwrap_or_default();
        if field.eq_ignore_ascii_case(name) {
            let value = parts
                .next()
                .map(|value| value.strip_prefix(b" ").unwrap_or(value))
                .unwrap_or_default();
            collected = Some(value.to_vec());
        } else if collected.is_some() {
            break;
        }
    }
    collected.filter(|value| !value.is_empty())
}

/// Parse one RFC 2047 encoded-word starting at `start`. Returns the index just
/// past its closing `?=`, plus charset, encoding and payload slices.
fn parse_encoded_word(value: &[u8], start: usize) -> Option<(usize, &[u8], u8, &[u8])> {
    let mut i = start + 2; // skip "=?"
    let charset_start = i;
    while i < value.len() && value[i] != b'?' {
        i += 1;
    }
    if i >= value.len() || i == charset_start {
        return None;
    }
    let charset = &value[charset_start..i];
    i += 1;
    let encoding = *value.get(i)?;
    if !matches!(encoding, b'B' | b'b' | b'Q' | b'q') {
        return None;
    }
    i += 1;
    if value.get(i) != Some(&b'?') {
        return None;
    }
    i += 1;
    let data_start = i;
    while i + 1 < value.len() {
        if value[i] == b'?' && value[i + 1] == b'=' {
            return Some((i + 2, charset, encoding, &value[data_start..i]));
        }
        i += 1;
    }
    None
}

fn header_text(message: &mail_parser::Message<'_>, name: &str) -> Option<String> {
    message
        .headers()
        .iter()
        .find(|header| header.name().eq_ignore_ascii_case(name))
        .and_then(|header| {
            let raw = message
                .raw_message
                .get(header.offset_start as usize..header.offset_end as usize)
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
                .map(|s| s.trim().to_owned());
            raw.or_else(|| match header.value() {
                mail_parser::HeaderValue::Text(text) => Some(text.trim().to_owned()),
                mail_parser::HeaderValue::TextList(list) => Some(list.join(" ").trim().to_owned()),
                _ => None,
            })
        })
        .filter(|value| !value.is_empty())
}

/// Metadata of a message file imported from disk: its own headers are the only
/// source, and there is no server flag or internal date to consult.
pub(crate) fn parse_file_header(raw: &[u8], imported_at: DateTime<Utc>) -> MessageRecord {
    let remote = RemoteHeader {
        uid: 0,
        flags: Vec::new(),
        internal_date: None,
        size: u32::try_from(raw.len()).ok(),
        header: raw.to_vec(),
    };
    parse_header(&remote, imported_at, crate::providers::for_imap_host(""))
}

/// Message identifiers of a threading header: brackets removed, empty values
/// and values over the 998-byte line limit skipped. Anything else that does not
/// parse yields nothing rather than failing the message.
pub(crate) fn thread_ids(value: &mail_parser::HeaderValue<'_>) -> Vec<String> {
    const MAX_ID_BYTES: usize = 998;
    value
        .as_text_list()
        .unwrap_or_default()
        .iter()
        .map(|id| {
            id.trim()
                .trim_start_matches('<')
                .trim_end_matches('>')
                .trim()
        })
        .filter(|id| {
            !id.is_empty() && id.len() <= MAX_ID_BYTES && !id.contains(char::is_whitespace)
        })
        .map(str::to_owned)
        .collect()
}

/// A header-only guess: a `multipart/mixed` container, a non-text single part
/// such as a bare PDF, or an explicit attachment disposition.
fn looks_like_attachment(message: &mail_parser::Message<'_>) -> bool {
    use mail_parser::MimeHeaders;
    let content_type = message.content_type();
    let kind = |value: &str| content_type.is_some_and(|ty| ty.ctype().eq_ignore_ascii_case(value));
    (kind("multipart")
        && content_type
            .and_then(|ty| ty.subtype())
            .is_some_and(|sub| sub.eq_ignore_ascii_case("mixed")))
        || (content_type.is_some() && !kind("text") && !kind("multipart") && !kind("message"))
        || message
            .content_disposition()
            .is_some_and(|disposition| disposition.ctype().eq_ignore_ascii_case("attachment"))
}

pub(crate) fn collect_addresses<'a>(
    groups: impl IntoIterator<Item = &'a Address<'a>>,
) -> Vec<MailAddress> {
    let mut out = Vec::new();
    for group in groups {
        out.extend(addresses(Some(group)));
    }
    out
}

fn addresses(addresses: Option<&Address<'_>>) -> Vec<MailAddress> {
    let Some(addresses) = addresses else {
        return Vec::new();
    };
    addresses
        .iter()
        .filter_map(|entry| {
            let address = entry.address.as_deref()?.trim();
            let (local, domain) = address.rsplit_once('@')?;
            if local.is_empty() || domain.is_empty() || address.chars().any(char::is_control) {
                return None;
            }
            Some(MailAddress {
                name: entry
                    .name
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned),
                address: address.to_owned(),
            })
        })
        .collect()
}

fn header_date(date: &mail_parser::DateTime) -> Option<DateTime<Utc>> {
    // mail-parser is intentionally lenient; validate calendar dates before
    // converting them, so e.g. February 30 does not silently roll into March.
    if !date.is_valid() {
        return None;
    }
    let local = NaiveDate::from_ymd_opt(
        i32::from(date.year),
        u32::from(date.month),
        u32::from(date.day),
    )?
    .and_hms_opt(
        u32::from(date.hour),
        u32::from(date.minute),
        u32::from(date.second),
    )?;
    let offset_seconds = (i32::from(date.tz_hour) * 3600 + i32::from(date.tz_minute) * 60)
        * if date.tz_before_gmt { -1 } else { 1 };
    FixedOffset::east_opt(offset_seconds)?
        .from_local_datetime(&local)
        .single()
        .map(|date| date.with_timezone(&Utc))
}

fn utc_string(date: DateTime<Utc>) -> String {
    date.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_header(remote: &RemoteHeader, sync_time: DateTime<Utc>) -> MessageRecord {
        super::parse_header(remote, sync_time, crate::providers::for_imap_host(""))
    }

    fn sync_time() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-10-18T04:05:06.789Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    fn remote(header: impl AsRef<[u8]>) -> RemoteHeader {
        RemoteHeader {
            uid: 42,
            flags: vec!["\\sEeN".into(), "\\FLAGGED".into(), "$Forwarded".into()],
            internal_date: None,
            size: Some(1024),
            header: header.as_ref().to_vec(),
        }
    }

    #[test]
    fn threading_headers_are_extracted_without_brackets() {
        let record = parse_header(
            &remote("In-Reply-To: <b@x.test>\r\nReferences: <a@x.test>\r\n <b@x.test>\r\n\r\n"),
            sync_time(),
        );
        assert_eq!(record.in_reply_to.as_deref(), Some("b@x.test"));
        assert_eq!(
            record.references_header.as_deref(),
            Some("a@x.test b@x.test")
        );
        let none = parse_header(&remote("Subject: x\r\n\r\n"), sync_time());
        assert_eq!((none.in_reply_to, none.references_header), (None, None));
        let long = format!("In-Reply-To: <{}@x.test>\r\n\r\n", "a".repeat(1000));
        assert_eq!(parse_header(&remote(long), sync_time()).in_reply_to, None);
    }

    #[test]
    fn coalesces_utf8_character_split_across_encoded_words() {
        use base64::Engine;
        let b64 = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
        // JavaMail-based senders can split one UTF-8 character across several
        // adjacent encoded-words. "吴生朴": 吴=E5 90 B4, 生=E7 94 9F, 朴=E6 9C B4.
        // Put each byte of 生 into its own word; mail-parser renders ◆◆◆.
        let subject = format!(
            "=?UTF-8?B?{}?= =?UTF-8?B?{}?= =?UTF-8?B?{}?= =?UTF-8?B?{}?= =?UTF-8?B?{}?=",
            b64(&[0xE5, 0x90, 0xB4]),
            b64(&[0xE7]),
            b64(&[0x94]),
            b64(&[0x9F]),
            b64(&[0xE6, 0x9C, 0xB4]),
        );
        let record = parse_header(&remote(format!("Subject: {subject}\r\n\r\n")), sync_time());
        assert_eq!(
            record.subject, "吴生朴",
            "split UTF-8 bytes must coalesce into one character"
        );
        assert!(!record.subject.contains('\u{fffd}'));

        // The folding variant seen in real OA mail: the split words are on a
        // folded continuation line.
        let folded = format!(
            "Subject: =?UTF-8?B?{}?=\r\n =?UTF-8?B?{}?= =?UTF-8?B?{}?= =?UTF-8?B?{}?=\r\n =?UTF-8?B?{}?=\r\n\r\n",
            b64(&[0xE5, 0x90, 0xB4]),
            b64(&[0xE7]),
            b64(&[0x94]),
            b64(&[0x9F]),
            b64(&[0xE6, 0x9C, 0xB4]),
        );
        let record = parse_header(&remote(folded), sync_time());
        assert_eq!(record.subject, "吴生朴");
    }

    #[test]
    fn decodes_long_split_folded_oa_subject() {
        use base64::Engine;
        let full = "[会议主题:网络安全讨论],已成功预定,在海西#12楼会议室一【12#】,请准时与会.";
        let bytes = full.as_bytes();
        // Simulate an OA sender that base64-encodes the subject in fixed 4-byte
        // chunks (cutting through multi-byte characters) and folds every word
        // onto its own line — exactly the shape found in synced mail.
        let words: Vec<String> = bytes
            .chunks(4)
            .map(|chunk| {
                format!(
                    "=?UTF-8?B?{}?=",
                    base64::engine::general_purpose::STANDARD.encode(chunk)
                )
            })
            .collect();
        let folded = format!("Subject: {}\r\n\r\n", words.join("\r\n "));
        let record = parse_header(&remote(folded), sync_time());
        assert_eq!(record.subject, full);
        assert!(!record.subject.contains('\u{fffd}'));
    }

    #[test]
    fn decodes_utf8_b_q_and_adjacent_encoded_words() {
        // Fixtures independently generated with Python base64/quopri, not the
        // decoder being tested: each example represents 中文主题.
        for subject in [
            "=?UTF-8?B?5Lit5paH5Li76aKY?=",
            "=?UTF-8?Q?=E4=B8=AD=E6=96=87=E4=B8=BB=E9=A2=98?=",
            "=?UTF-8?B?5Lit5paH?= =?UTF-8?B?5Li76aKY?=",
            "=?UTF-8?B?5Lit5paH?=\r\n\t=?UTF-8?B?5Li76aKY?=",
        ] {
            let record = parse_header(&remote(format!("Subject: {subject}\r\n\r\n")), sync_time());
            assert_eq!(record.subject, "中文主题");
        }
    }

    #[test]
    fn decodes_chinese_legacy_charsets_and_sender_names() {
        // Python: base64.b64encode("中文主题".encode(charset)); sender 林晓
        // is wdbP/g== in GBK. GB18030's four-byte 𠮷 exercises full_encoding.
        for (charset, encoded, expected) in [
            ("GBK", "1tDOxNb3zOI=", "中文主题"),
            ("GB2312", "1tDOxNb3zOI=", "中文主题"),
            ("GB18030", "lTSyNdbQzsTW98zi", "𠮷中文主题"),
        ] {
            let record = parse_header(
                &remote(format!(
                    "Subject: =?{charset}?B?{encoded}?=\r\nFrom: =?GBK?B?wdbP/g==?= <lin@example.com>\r\n\r\n"
                )),
                sync_time(),
            );
            assert_eq!(record.subject, expected);
            assert_eq!(record.from_name.as_deref(), Some("林晓"));
            assert_eq!(record.from_address, "lin@example.com");
        }
    }

    #[test]
    fn expands_address_groups_and_retains_all_header_metadata() {
        let record = parse_header(
            &remote(concat!(
                "From: First <first@example.com>, Second <second@example.com>\r\n",
                "To: Team: Alice <alice@example.com>, bob@example.com; Other: carol@example.com;\r\n",
                "Cc: Dan <dan@example.com>\r\n",
                "Reply-To: Replies: reply@example.com, backup@example.com;\r\n",
                "Message-ID: <unique@example.com>\r\n\r\n",
            )),
            sync_time(),
        );
        assert_eq!(record.uid, 42);
        assert_eq!(record.from_name.as_deref(), Some("First"));
        assert_eq!(record.from_address, "first@example.com");
        assert_eq!(
            record
                .to_addresses
                .iter()
                .map(|address| address.address.as_str())
                .collect::<Vec<_>>(),
            ["alice@example.com", "bob@example.com", "carol@example.com"]
        );
        assert_eq!(record.to_addresses[0].name.as_deref(), Some("Alice"));
        assert_eq!(record.cc_addresses[0].address, "dan@example.com");
        assert_eq!(record.reply_to_addresses.len(), 2);
        assert_eq!(
            record.message_id_header.as_deref(),
            Some("unique@example.com")
        );
        assert_eq!(record.size, Some(1024));
        assert!(record.is_read && record.is_flagged && !record.has_attachment);
        assert_eq!(record.flags, ["\\sEeN", "\\FLAGGED", "$Forwarded"]);
    }

    #[test]
    fn missing_subject_and_broken_from_do_not_discard_other_fields() {
        for broken in [
            "",
            "<>",
            "not an address",
            "Broken <>",
            "Broken <not an address>",
        ] {
            let record = parse_header(
                &remote(format!("From: {broken}\r\nTo: valid@example.com\r\n\r\n")),
                sync_time(),
            );
            assert_eq!(record.subject, "");
            assert_eq!(record.from_address, "");
            assert!(record.from_name.is_none());
            assert_eq!(record.to_addresses[0].address, "valid@example.com");
        }
        let record = parse_header(&remote(b"\xff\x00malformed\r\n\r\n"), sync_time());
        assert_eq!(record.received_at, "2026-10-18T04:05:06.789Z");
        assert!(record.sent_at.is_none());
    }

    #[test]
    fn received_time_prefers_internaldate_then_date_then_sync_time() {
        let mut message = remote("Date: Fri, 18 Sep 2026 10:00:00 +0800\r\n\r\n");
        let from_header = parse_header(&message, sync_time());
        assert_eq!(from_header.received_at, "2026-09-18T02:00:00.000Z");
        assert_eq!(
            from_header.sent_at.as_deref(),
            Some("2026-09-18T02:00:00.000Z")
        );
        message.internal_date =
            Some(DateTime::parse_from_rfc3339("2026-09-19T08:09:10.123-05:00").unwrap());
        let from_internal = parse_header(&message, sync_time());
        assert_eq!(from_internal.received_at, "2026-09-19T13:09:10.123Z");
        assert_eq!(from_internal.sent_at, from_header.sent_at);
        for header in [
            "",
            "Date: broken\r\n\r\n",
            "Date: 30 Feb 2026 10:00:00 +0800\r\n\r\n",
        ] {
            let fallback = parse_header(&remote(header), sync_time());
            assert_eq!(fallback.received_at, "2026-10-18T04:05:06.789Z");
            assert!(fallback.sent_at.is_none());
        }
    }

    #[test]
    fn canonical_utc_dates_sort_in_chronological_order_across_timezones() {
        let dates = [
            ("18 Sep 2026 00:30:00 +0800", "2026-09-17T16:30:00.000Z"),
            ("17 Sep 2026 17:00:00 +0000", "2026-09-17T17:00:00.000Z"),
            ("17 Sep 2026 10:30:00 -0700", "2026-09-17T17:30:00.000Z"),
        ];
        let records: Vec<_> = dates
            .iter()
            .map(|(date, expected)| {
                let record = parse_header(&remote(format!("Date: {date}\r\n\r\n")), sync_time());
                assert_eq!(&record.received_at, expected);
                record
            })
            .collect();
        for pair in records.windows(2) {
            assert!(pair[0].received_at < pair[1].received_at);
            assert!(
                DateTime::parse_from_rfc3339(&pair[0].received_at).unwrap()
                    < DateTime::parse_from_rfc3339(&pair[1].received_at).unwrap()
            );
        }
    }

    #[test]
    fn empty_flags_and_missing_metadata_remain_empty() {
        let mut message = remote("\r\n");
        message.flags.clear();
        message.size = None;
        let record = parse_header(&message, sync_time());
        assert!(!record.is_read && !record.is_flagged && !record.has_attachment);
        assert!(record.message_id_header.is_none());
        assert!(
            record.to_addresses.is_empty()
                && record.cc_addresses.is_empty()
                && record.reply_to_addresses.is_empty()
        );
        assert!(record.size.is_none());
    }

    #[test]
    fn collects_folded_and_repeated_to_cc_and_reply_to_headers() {
        let raw = concat!(
            "From: Alice <alice@example.com>\r\n",
            "To: Bob <bob@example.com>,\r\n",
            " Carol <carol@example.com>\r\n",
            "To: Dave <dave@example.com>\r\n",
            "Cc: One <one@example.com>,\r\n",
            "\tTwo <two@example.com>\r\n",
            "Cc: Three <three@example.com>\r\n",
            "Cc: Four <four@example.com>\r\n",
            "Reply-To: reply1@example.com\r\n",
            "Reply-To: reply2@example.com\r\n",
            "\r\n",
        );
        let record = parse_header(&remote(raw), sync_time());
        fn addrs(list: &[MailAddress]) -> Vec<&str> {
            list.iter().map(|entry| entry.address.as_str()).collect()
        }
        assert_eq!(
            addrs(&record.to_addresses),
            vec!["bob@example.com", "carol@example.com", "dave@example.com"]
        );
        assert_eq!(
            addrs(&record.cc_addresses),
            vec![
                "one@example.com",
                "two@example.com",
                "three@example.com",
                "four@example.com",
            ]
        );
        assert_eq!(
            addrs(&record.reply_to_addresses),
            vec!["reply1@example.com", "reply2@example.com"]
        );
    }
}

#[cfg(test)]
mod attachment_tests {
    use super::*;

    fn has_attachment(headers: &str) -> bool {
        let remote = RemoteHeader {
            uid: 1,
            flags: Vec::new(),
            internal_date: None,
            size: None,
            header: format!("{headers}\r\n\r\n").into_bytes(),
        };
        parse_header(&remote, Utc::now(), crate::providers::for_imap_host("")).has_attachment
    }

    #[test]
    fn attachment_is_inferred_from_content_type_and_disposition() {
        assert!(has_attachment("Content-Type: multipart/mixed; boundary=b"));
        assert!(has_attachment("Content-Type: application/pdf; name=a.pdf"));
        assert!(has_attachment(
            "Content-Type: text/plain\r\nContent-Disposition: attachment; filename=n.txt"
        ));
        for plain in [
            "Content-Type: text/html; charset=utf-8",
            "Content-Type: multipart/alternative; boundary=b",
            "Content-Type: multipart/related; boundary=b",
            "Subject: no content type",
        ] {
            assert!(!has_attachment(plain), "{plain}");
        }
    }
}
