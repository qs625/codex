use super::ContextualUserFragment;

#[derive(Debug, Clone, PartialEq)]
pub struct UserInstructions {
    pub directory: String,
    pub text: String,
}

impl ContextualUserFragment for UserInstructions {
    const ROLE: &'static str = "user";
    const START_MARKER: &'static str = "# Instructions for ";
    const END_MARKER: &'static str = "</INSTRUCTIONS>";

    fn body(&self) -> String {
        format!("{}\n\n<INSTRUCTIONS>\n{}\n", self.directory, self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_generic_instruction_marker() {
        let rendered = UserInstructions {
            directory: "/workspace".to_string(),
            text: "body".to_string(),
        }
        .render();

        assert_eq!(
            rendered,
            "# Instructions for /workspace\n\n<INSTRUCTIONS>\nbody\n</INSTRUCTIONS>"
        );
    }
}
