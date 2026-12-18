//! Analyse de la barre de commande Git intégrée.

/// Découpe une sous-commande Git en conservant les arguments entre
/// guillemets et les chemins Windows.
///
/// Gère les guillemets simples et doubles ; une barre oblique inverse n'est
/// un échappement que devant le guillemet actif (`C:\work` reste intact).
pub fn split_command(command: &str) -> Result<Vec<String>, String> {
    let chars: Vec<char> = command.chars().collect();
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut token_started = false;
    let mut index = 0;

    while index < chars.len() {
        let ch = chars[index];
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                } else if ch == '\\' && chars.get(index + 1) == Some(&q) {
                    current.push(q);
                    index += 1;
                } else {
                    current.push(ch);
                }
                token_started = true;
            }
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                token_started = true;
            }
            None if ch.is_whitespace() => {
                if token_started {
                    args.push(std::mem::take(&mut current));
                    token_started = false;
                }
            }
            None => {
                current.push(ch);
                token_started = true;
            }
        }
        index += 1;
    }

    if quote.is_some() {
        return Err("Guillemet non fermé dans la commande.".to_string());
    }
    if token_started {
        args.push(current);
    }
    Ok(args)
}
