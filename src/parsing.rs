use crate::__private::Input;
use core::cell::Cell;

pub(crate) fn is_number(text: &str) -> bool {
    let (mantissa, exponent) = match text.find(['e', 'E']) {
        Some(index) => (&text[..index], Some(&text[index + 1..])),
        None => (text, None),
    };
    let mut digits = 0_usize;
    let mut dot = false;
    for byte in mantissa.bytes() {
        match byte {
            b'0'..=b'9' => digits += 1,
            b'.' if !dot && digits > 0 => dot = true,
            _ => return false,
        }
    }
    if digits == 0 {
        return false;
    }
    match exponent {
        None => true,
        Some(exponent) => {
            let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
            !exponent.is_empty() && exponent.bytes().all(|byte| byte.is_ascii_digit())
        }
    }
}

/// Whether `value` can be the value of an option that was given in its own argument. `number` is
/// [`is_number`] when the option accepts negative numbers.
pub(crate) fn accepts_value<'a>(value: impl Input<'a>, number: Option<fn(&str) -> bool>) -> bool {
    let value = value.bytes();
    let Some(rest) = value.strip_prefix(b"-") else {
        return true;
    };
    rest.is_empty() || number.is_some_and(|number| core::str::from_utf8(rest).is_ok_and(number))
}

pub(crate) fn negative_number<'a>(
    raw: Option<&Cell<Option<&'a [u8]>>>,
    short: char,
    number: fn(&str) -> bool,
) -> Option<&'a str> {
    let raw = core::str::from_utf8(raw?.get()?).ok()?;
    let rest = raw.strip_prefix('-')?;
    (rest.starts_with(short) && number(rest)).then_some(raw)
}

#[doc(hidden)]
pub struct RawArgs<'r, 'a, I> {
    iter: I,
    last: &'r Cell<Option<&'a [u8]>>,
}

impl<'r, 'a, I> RawArgs<'r, 'a, I> {
    #[doc(hidden)]
    pub fn new(iter: I, last: &'r Cell<Option<&'a [u8]>>) -> Self {
        Self { iter, last }
    }
}

impl<'a, A: Input<'a>, I: Iterator<Item = A>> Iterator for RawArgs<'_, 'a, I> {
    type Item = A;

    fn next(&mut self) -> Option<A> {
        let item = self.iter.next();
        self.last.set(item.map(Input::bytes));
        item
    }
}
