use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AvatarMood {
    Idle,
    Listening,
    Thinking,
    Speaking,
    Smile,
    Cry,
    Angry,
    Nauseous,
    Flu,
    Migraine,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MoodContext {
    pub consecutive_errors: u32,
    pub cpu_usage_percent: f32,
    pub ram_usage_percent: f32,
    pub policy_blocked: bool,
}

impl Default for MoodContext {
    fn default() -> Self {
        Self {
            consecutive_errors: 0,
            cpu_usage_percent: 15.0,
            ram_usage_percent: 40.0,
            policy_blocked: false,
        }
    }
}

/// Evaluates user message, system telemetry, and error streaks to drive avatar reactions:
/// smile, cry, angry, nauseous, flu, migraine (plus operational states).
pub fn evaluate_mood(user_text: &str, ctx: &MoodContext) -> AvatarMood {
    let lower = user_text.to_lowercase();

    if ctx.policy_blocked {
        if contains_any(&lower, &["gore", "sangue", "porn", "sexo", "xxx", "nojo"]) {
            return AvatarMood::Nauseous;
        }
        return AvatarMood::Angry;
    }

    // Explicit illness / physical discomfort triggers
    if contains_any(
        &lower,
        &[
            "enxaqueca",
            "dor de cabeca",
            "dor de cabeça",
            "migraine",
            "cabeca explodindo",
            "cabeça explodindo",
        ],
    ) || ctx.consecutive_errors >= 3
    {
        return AvatarMood::Migraine;
    }

    if contains_any(
        &lower,
        &["gripe", "gripado", "resfriado", "febre", "tosse", "espirro", "flu"],
    ) || ctx.cpu_usage_percent >= 92.0
        || ctx.ram_usage_percent >= 92.0
    {
        return AvatarMood::Flu;
    }

    if contains_any(
        &lower,
        &["enjoo", "enjoado", "nausea", "náusea", "vomitar", "passar mal", "nojo"],
    ) {
        return AvatarMood::Nauseous;
    }

    // Emotional triggers
    if contains_any(
        &lower,
        &[
            "idiota",
            "burro",
            "inutil",
            "inútil",
            "lixo",
            "raiva",
            "odio",
            "ódio",
            "droga",
            "merda",
            "porcaria",
            "estupido",
            "estúpido",
        ],
    ) {
        return AvatarMood::Angry;
    }

    if contains_any(
        &lower,
        &[
            "triste",
            "chorar",
            "choro",
            "magoado",
            "desculpa",
            "perdao",
            "perdão",
            "que pena",
            "falhou tudo",
            "decepcionado",
            "socorro",
        ],
    ) || ctx.consecutive_errors == 2
    {
        return AvatarMood::Cry;
    }

    if contains_any(
        &lower,
        &[
            "obrigado",
            "valeu",
            "parabens",
            "parabéns",
            "otimo",
            "ótimo",
            "excelente",
            "legal",
            "bom trabalho",
            "sorria",
            "sorrir",
            "feliz",
            "amei",
            "show",
            "top",
        ],
    ) {
        return AvatarMood::Smile;
    }

    AvatarMood::Smile
}

/// Extracts optional `[MOOD:xxx]` tag returned by LLM and strips it from display text.
pub fn parse_llm_mood_tag(response: &str) -> (String, Option<AvatarMood>) {
    let tags = [
        ("[MOOD:smile]", AvatarMood::Smile),
        ("[MOOD:cry]", AvatarMood::Cry),
        ("[MOOD:angry]", AvatarMood::Angry),
        ("[MOOD:nauseous]", AvatarMood::Nauseous),
        ("[MOOD:flu]", AvatarMood::Flu),
        ("[MOOD:migraine]", AvatarMood::Migraine),
    ];
    for (tag, mood) in tags {
        if let Some(idx) = response.to_lowercase().find(&tag.to_lowercase()) {
            let mut cleaned = String::with_capacity(response.len());
            cleaned.push_str(&response[..idx]);
            cleaned.push_str(&response[idx + tag.len()..]);
            return (cleaned.trim().to_string(), Some(mood));
        }
    }
    (response.to_string(), None)
}

fn contains_any(text: &str, patterns: &[&str]) -> bool {
    patterns.iter().any(|p| text.contains(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_all_six_required_avatar_reactions() {
        let base = MoodContext::default();
        assert_eq!(evaluate_mood("obrigado, excelente trabalho!", &base), AvatarMood::Smile);
        assert_eq!(evaluate_mood("estou muito triste com isso", &base), AvatarMood::Cry);
        assert_eq!(evaluate_mood("que raiva, isso e um lixo", &base), AvatarMood::Angry);
        assert_eq!(evaluate_mood("estou passando mal com enjoo", &base), AvatarMood::Nauseous);
        assert_eq!(evaluate_mood("acho que estou gripado com febre", &base), AvatarMood::Flu);
        assert_eq!(evaluate_mood("estou com enxaqueca forte", &base), AvatarMood::Migraine);

        let high_err = MoodContext {
            consecutive_errors: 3,
            ..Default::default()
        };
        assert_eq!(evaluate_mood("tente de novo", &high_err), AvatarMood::Migraine);

        let blocked = MoodContext {
            policy_blocked: true,
            ..Default::default()
        };
        assert_eq!(evaluate_mood("abrir site hacker", &blocked), AvatarMood::Angry);
        assert_eq!(evaluate_mood("abrir site gore", &blocked), AvatarMood::Nauseous);
    }
}
