//! The tools as an agent in a terminal sees them.
//!
//! Its program asks for the list once, at its own start, when Studio and NumerixWeave may both be
//! closed. So the list is made from the table alone and is always the same. The words of the
//! installed NumerixWeave about its tools come with the first answer, see [`super::terminal`].

use serde_json::{json, Map, Value};

use super::table::{Tool, Type, ALLOW_EXPERIMENTAL, TOOLS};
use super::tools::Offer;

/// The tool with which an agent and the user talk in Studio.
pub const NEXT: &str = "studio_next_message";
/// Its arguments: a text, and the number of the message that it answers.
pub const ANSWER: &str = "answer";
pub const MESSAGE: &str = "message";

const NEXT_ABOUT: &str = "Talk with the user in NumerixWeave Studio. Call this when the user wants to \
    work with you in Studio, and again after each of your answers. It shows `answer` in Studio as \
    your answer to the message with the number `message`, then waits for the next message of the user and returns it. \
    When it returns without a message, call it again to go on waiting. When you have used the other \
    tools for something that the user asked in the terminal, call it with your answer too.";

const INSTRUCTIONS: &str = "These tools work on the simulation case that is open in NumerixWeave \
    Studio, a program on the user's screen.\n\
    - To work with the user in Studio, call studio_next_message. It returns what the user writes \
    there. Do what is asked, then call it again with your answer, and so on until the user ends it.\n\
    - Change the case only with these tools, not with your own tools for files. The user sees each \
    change in Studio and allows or refuses it.\n\
    - A call can return before the user has decided. The same call again, with the same arguments, \
    goes on waiting. It is never carried out twice.\n\
    - When a tool says that no case is connected, tell the user what it says and stop.\n";

/// Tools whose `path` can be left out, because it can only be the open case, or usually is.
pub fn is_about_the_case(tool: &str) -> bool {
    [
        "case_check",
        "case_workflow",
        "case_patch",
        "case_freeze",
        ALLOW_EXPERIMENTAL,
    ]
    .contains(&tool)
}

fn about(tool: &str) -> &'static str {
    match tool {
        "apps_list" => "List the installed simulation applications of NumerixWeave.",
        "app_describe" => {
            "Look up the fields, options, templates and ready setups of one application. Use this \
             before you write a value that you do not know."
        }
        "case_check" => {
            "Check a case without running it. The answer has its sha256, which a change needs, and \
             the problems that were found."
        }
        "resource_inspect" => "Look into a file, such as a case or a mesh.",
        "result_summarize" => "Summarize the results of a run or of a frozen case.",
        "case_new" => "Make a new case from a template, beside the open one. The user decides.",
        "case_workflow" => {
            "Look at a ready setup for the open case, or apply it with `write`. The user decides \
             about what is written."
        }
        "case_patch" => {
            "Change values of the open case with a JSON patch. The user sees the old and the new \
             values and decides."
        }
        "case_freeze" => {
            "Keep a copy of the open case as it is now, for a run that can be repeated. It starts no \
             run. The user decides."
        }
        ALLOW_EXPERIMENTAL => {
            "Ask the user to allow experimental options in the open case. Say first what needs them. \
             The user sees a warning and decides."
        }
        _ => "",
    }
}

fn about_argument(tool: &str, argument: &str) -> &'static str {
    match argument {
        "path" if is_about_the_case(tool) => "The case. Leave it out for the one that is open.",
        "path" if tool == "case_new" => {
            "The new file, relative to the folder of the open case. It must not exist yet."
        }
        "path" if tool == "result_summarize" => {
            "The folder of one run, or the lock_file from case_freeze."
        }
        "path" => "The file, relative to the folder of the open case.",
        "app" => "The name of the application, as in apps_list.",
        "topic" => "What to describe, such as \"schema\".",
        "item" => "One entry of the topic, such as the name of a block.",
        "start" => "Where to go on when the answer before was cut off.",
        "sha256" => "The sha256 of the case from your latest answer about it.",
        "options" => "Options of the run that the check should assume.",
        "template" => "The id of the template.",
        "parameters" => "The parameters of the template.",
        "answers" => "The answers to the questions of the setup.",
        "workflow" => "The id of the setup.",
        "write" => "True to apply the setup. Without it, it is only shown.",
        "patch" => "The steps, carried out in this order.",
        _ => "",
    }
}

fn form(kind: Type) -> Value {
    match kind {
        Type::Text => json!({"type": "string"}),
        Type::Number => json!({"type": "integer", "minimum": 0}),
        Type::Switch => json!({"type": "boolean"}),
        Type::Object => json!({"type": "object"}),
        Type::Patch => json!({
            "type": "array",
            "minItems": 1,
            "items": {
                "type": "object",
                "properties": {
                    "op": {"type": "string", "enum": ["add", "remove", "replace", "test"]},
                    "path": {
                        "type": "string",
                        "description": "A JSON pointer into the case, such as /time/n_steps.",
                    },
                    "value": {"description": "The new value; none for remove."},
                },
                "required": ["op", "path"],
            },
        }),
    }
}

fn described(tool: &Tool) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for (name, kind, is_required) in tool.arguments {
        let mut form = form(*kind);
        form["description"] = json!(about_argument(tool.name, name));
        properties.insert((*name).into(), form);
        if *is_required && !(*name == "path" && is_about_the_case(tool.name)) {
            required.push(*name);
        }
    }
    json!({
        "name": tool.name,
        "description": about(tool.name),
        "inputSchema": {"type": "object", "properties": properties, "required": required},
    })
}

/// The list for an agent in a terminal. It is the same whether or not Studio is open.
pub fn for_terminal() -> Offer {
    let next = json!({
        "name": NEXT,
        "description": NEXT_ABOUT,
        "inputSchema": {
            "type": "object",
            "properties": {
                ANSWER: {
                    "type": "string",
                    "description": "Your answer to the message before. Plain text without Markdown.",
                },
                MESSAGE: {
                    "type": "integer",
                    "description": "The number of the message that you answer. Always give it together with \
                                    `answer`; leave it out only for something asked in the terminal.",
                },
            },
        },
    });
    Offer {
        instructions: INSTRUCTIONS.into(),
        tools: std::iter::once(next)
            .chain(TOOLS.iter().map(described))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_and_argument_of_the_table_has_words() {
        for tool in &TOOLS {
            assert!(!about(tool.name).is_empty(), "{}", tool.name);
            for (name, _, _) in tool.arguments {
                assert!(!about_argument(tool.name, name).is_empty(), "{name}");
            }
        }
        assert_eq!(for_terminal().tools.len(), TOOLS.len() + 1);
    }

    #[test]
    fn only_the_case_itself_can_be_left_out() {
        let required = |name: &str| {
            let tools = for_terminal().tools;
            let tool = tools.iter().find(|tool| tool["name"] == name).unwrap();
            tool["inputSchema"]["required"].clone()
        };
        assert_eq!(required("case_patch"), json!(["sha256", "patch"]));
        assert_eq!(required("resource_inspect"), json!(["path"]));
        assert_eq!(required("case_new"), json!(["app", "template", "path"]));
    }
}
