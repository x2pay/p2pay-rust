//! Helpers for the hosted deposit page (`payUrl`).
//!
//! Embed it in an iframe on your site; the page posts `ready`, `resize`
//! (`height`), `status` (`status`) and `completed` (`redirectUrl`) messages to
//! the parent frame, each with `source: "p2pay"`.

use crate::error::{Error, Result};

/// Page language (`?lang=`). Default Thai.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PayLang {
    /// ไทย (default)
    Th,
    /// English
    En,
    /// 中文
    Zh,
}

impl PayLang {
    /// Wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            PayLang::Th => "th",
            PayLang::En => "en",
            PayLang::Zh => "zh",
        }
    }
}

/// What the page does on completion (`?redirect=`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PayRedirect {
    /// Navigate the whole window to `redirectUrl` (default).
    Top,
    /// Navigate inside the frame.
    SelfFrame,
    /// Never navigate — handle the `completed` message yourself.
    Off,
}

impl PayRedirect {
    /// Wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            PayRedirect::Top => "top",
            PayRedirect::SelfFrame => "self",
            PayRedirect::Off => "off",
        }
    }
}

/// Display options for the hosted page.
///
/// ```
/// use p2pay::pay_page::{PayPageOptions, PayLang, PayRedirect};
///
/// let url = PayPageOptions::new()
///     .lang(PayLang::En)
///     .theme("auto")
///     .redirect(PayRedirect::Off)
///     .apply("https://pay.example.com/pay/9f2c")
///     .unwrap();
/// assert_eq!(url, "https://pay.example.com/pay/9f2c?lang=en&theme=auto&redirect=off");
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PayPageOptions {
    /// `?lang=`
    pub lang: Option<PayLang>,
    /// `?theme=` — `dark`, `light`, `auto`, or any [`PayTheme`](crate::PayTheme) id.
    pub theme: Option<String>,
    /// `?redirect=`
    pub redirect: Option<PayRedirect>,
}

impl PayPageOptions {
    /// No options (page defaults).
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the language.
    pub fn lang(mut self, lang: PayLang) -> Self {
        self.lang = Some(lang);
        self
    }

    /// Set the theme (`dark` · `light` · `auto` · a palette id). Overrides the order's `payTheme`.
    pub fn theme(mut self, theme: impl ToString) -> Self {
        self.theme = Some(theme.to_string());
        self
    }

    /// Set the completion behaviour.
    pub fn redirect(mut self, redirect: PayRedirect) -> Self {
        self.redirect = Some(redirect);
        self
    }

    /// Append these options to a `payUrl`, keeping any query it already has.
    pub fn apply(&self, pay_url: &str) -> Result<String> {
        let mut url =
            url::Url::parse(pay_url).map_err(|e| Error::InvalidInput(format!("pay_url: {e}")))?;
        {
            let mut q = url.query_pairs_mut();
            if let Some(l) = self.lang {
                q.append_pair("lang", l.as_str());
            }
            if let Some(t) = &self.theme {
                q.append_pair("theme", t);
            }
            if let Some(r) = self.redirect {
                q.append_pair("redirect", r.as_str());
            }
        }
        if url.query() == Some("") {
            url.set_query(None);
        }
        Ok(url.into())
    }
}

/// An `<iframe>` snippet for a `payUrl`, with the resize/completed listener
/// from the docs. HTML-escapes the URL.
pub fn iframe_html(pay_url: &str) -> String {
    let src = pay_url
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<iframe id="p2pay" src="{src}" width="100%" height="640"
        style="border:0;border-radius:14px" allow="clipboard-write"></iframe>
<script>
  addEventListener('message', (e) => {{
    const m = e.data;
    if (!m || m.source !== 'p2pay') return;
    if (m.type === 'resize')    document.getElementById('p2pay').height = m.height;
    if (m.type === 'completed') location.href = m.redirectUrl;
  }});
</script>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_options_leaves_url() {
        assert_eq!(
            PayPageOptions::new()
                .apply("https://x.test/pay/abc")
                .unwrap(),
            "https://x.test/pay/abc"
        );
    }

    #[test]
    fn keeps_existing_query() {
        let u = PayPageOptions::new()
            .lang(PayLang::Zh)
            .apply("https://x.test/pay/abc?a=1")
            .unwrap();
        assert_eq!(u, "https://x.test/pay/abc?a=1&lang=zh");
    }

    #[test]
    fn iframe_escapes() {
        assert!(iframe_html("https://x.test/p?a=1&b=\"2\"").contains("a=1&amp;b=&quot;2&quot;"));
    }
}
