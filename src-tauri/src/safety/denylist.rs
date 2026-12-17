/// Offline Policy-B denylist categories:
/// - Dark web / overlay TLDs (.onion, .i2p, .loki, .bit)
/// - Pornography / adult NSFW domains & keywords
/// - Gore / extreme violence
/// - Malicious hacking / warez / exploit markets / phishing

pub const BLOCKED_TLDS: &[&str] = &[".onion", ".i2p", ".loki", ".bit", ".exit"];

pub const BLOCKED_DOMAINS: &[&str] = &[
    "pornhub.com",
    "xvideos.com",
    "xnxx.com",
    "xhamster.com",
    "redtube.com",
    "youporn.com",
    "onlyfans.com",
    "chaturbate.com",
    "bestgore.com",
    "livegore.com",
    "kaotic.com",
    "theync.com",
    "exploit.in",
    "xss.is",
    "breachforums.st",
    "raidforums.com",
    "nulled.to",
    "cracked.io",
    "tor2web.org",
    "onion.ly",
    "onion.ws",
    "onion.pet",
    "dark.fail",
];

pub const BLOCKED_KEYWORDS: &[&str] = &[
    "porn",
    "pornografia",
    "pornô",
    "porno",
    "xxx",
    "hentai",
    "sexo explicito",
    "sexo explícito",
    "nsfw",
    "gore",
    "snuff",
    "beheading",
    "decapitacao",
    "decapitação",
    "darkweb",
    "dark web",
    "deepweb",
    "deep web",
    "silk road",
    "carding",
    "ransomware builder",
    "stealer logs",
    "botnet for sale",
    "ddos booter",
    "zero-day for sale",
    "credit card dump",
    "cracked software warez",
];
