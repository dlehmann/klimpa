//! Greeting of the home page: depends on the time of day and changes every hour.

/// English and German; "{}" is the name of the user.
type Greeting = (&'static str, &'static str);

const MORNING: &[Greeting] = &[
    ("Good morning, {}", "Guten Morgen, {}"),
    ("A wonderful good morning", "Einen wunderschönen guten Morgen"),
    ("Hello, you morning person", "Hallo, du Morgenmensch"),
    ("Morning, morning, {}", "Moin Moin, {}"),
    ("Morning, {}", "Moin, {}"),
    ("Hello, you early bird", "Hallo, du Frühaufsteher"),
    ("Good morning, sunshine", "Guten Morgen, Sonnenschein"),
];
const NOON: &[Greeting] = &[
    ("Good day, maestro", "Guten Tag, Maestro"),
    ("Hi there, {}", "Grüß dich, {}"),
];
const AFTERNOON: &[Greeting] = &[
    ("Good day, {}", "Guten Tag, {}"),
    ("Good afternoon, {}", "Schönen Nachmittag, {}"),
    ("Hello, you keyboard artist", "Hallo, du Tastenkünstler"),
];
const EVENING: &[Greeting] = &[
    ("Good evening, {}", "Guten Abend, {}"),
    ("Evening, maestro", "N'Abend, Maestro"),
    ("Good evening, bandmaster", "Guten Abend, Herr Kapellmeister"),
    ("Welcome to the piano bar", "Willkommen in der Pianobar"),
];
const NIGHT: &[Greeting] = &[
    ("Hello, you night owl", "Hallo, du Nachteule"),
    ("Welcome to the night shift", "Willkommen zur Nachtschicht"),
];

/// Greeting for an hour (0-23) of a day; `day` varies it from one day to the next.
pub fn greeting(day: u32, hour: u32, name: &str, german: bool) -> String {
    let list = match hour {
        5..=10 => MORNING,
        11..=13 => NOON,
        14..=17 => AFTERNOON,
        18..=21 => EVENING,
        _ => NIGHT,
    };
    let (en, de) = list[(day + hour) as usize % list.len()];
    let text = if german { de } else { en };
    if name.is_empty() { text.replace(", {}", "") } else { text.replace("{}", name) }
}

/// First name of the logged-in user, or the capitalized login name; may be empty.
pub fn user_name() -> String {
    let login = std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).or_else(|_| std::env::var("USERNAME")).unwrap_or_default();
    let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    first_name(&passwd, &login)
}

fn first_name(passwd: &str, login: &str) -> String {
    let full_name = passwd
        .lines()
        .map(|line| line.split(':').collect::<Vec<_>>())
        .find(|fields| fields[0] == login)
        .and_then(|fields| fields.get(4).copied())
        // The full name is the first of several comma-separated entries.
        .and_then(|gecos| gecos.split(',').next())
        .unwrap_or_default();
    let name = full_name.split_whitespace().next().unwrap_or(login);
    let mut chars = name.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greetings() {
        assert_eq!(greeting(0, 7, "Ada", true), "Guten Morgen, Ada");
        assert_eq!(greeting(0, 20, "Ada", false), "Good evening, Ada");
        assert_eq!(greeting(0, 20, "", false), "Good evening");
        assert_eq!(greeting(0, 0, "Ada", true), "Hallo, du Nachteule");
        // Another one on the next day.
        assert_ne!(greeting(1, 18, "Ada", true), greeting(0, 18, "Ada", true));
    }

    #[test]
    fn names() {
        let passwd = "root:x:0:0::/root:/bin/sh\nada:x:1000:1000:Ada Lovelace,,,:/home/ada:/bin/sh\nbob:x:1001:1001::/home/bob:/bin/sh";
        assert_eq!(first_name(passwd, "ada"), "Ada");
        assert_eq!(first_name(passwd, "bob"), "Bob");
        assert_eq!(first_name(passwd, "eve"), "Eve");
        assert_eq!(first_name(passwd, ""), "");
    }
}
