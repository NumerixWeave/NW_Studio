//! The closed list of what an agent can ask for.
//!
//! A tool or an argument that is not in this list is refused, also when a later version of the
//! case tools offers it. Starting a run, everything about clusters, and adding a readable folder
//! are not in the list, so no setting can allow them.

use serde_json::{Map, Value};

/// What a call does, which decides whether it needs a click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Reads about the applications, no file of the user.
    LookUp,
    /// Reads the file in `path`.
    Read,
    /// Reads the results of a run.
    Results,
    /// Changes the open case.
    Change,
    /// Shows what a workflow would change, and changes the open case with `write`.
    Workflow,
    /// Makes a new case in the folder of the open one.
    Create,
    /// Freezes the open case.
    Freeze,
    /// Switches on experimental options. Studio does this itself; the case tools refuse it.
    AllowExperimental,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Type {
    Text,
    Number,
    Switch,
    Object,
    Patch,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Tool {
    pub name: &'static str,
    pub kind: Kind,
    pub(super) arguments: &'static [(&'static str, Type, bool)],
}

const REQUIRED: bool = true;
const OPTIONAL: bool = false;

/// Studio's own tool.
pub const ALLOW_EXPERIMENTAL: &str = "allow_experimental_options";

pub const TOOLS: [Tool; 10] = [
    Tool {
        name: "apps_list",
        kind: Kind::LookUp,
        arguments: &[],
    },
    Tool {
        name: "app_describe",
        kind: Kind::LookUp,
        arguments: &[
            ("app", Type::Text, REQUIRED),
            ("topic", Type::Text, REQUIRED),
            ("item", Type::Text, OPTIONAL),
            ("start", Type::Number, OPTIONAL),
        ],
    },
    Tool {
        name: "case_check",
        kind: Kind::Read,
        arguments: &[
            ("path", Type::Text, REQUIRED),
            ("app", Type::Text, OPTIONAL),
            ("options", Type::Object, OPTIONAL),
        ],
    },
    Tool {
        name: "resource_inspect",
        kind: Kind::Read,
        arguments: &[
            ("path", Type::Text, REQUIRED),
            ("app", Type::Text, OPTIONAL),
            ("start", Type::Number, OPTIONAL),
        ],
    },
    Tool {
        name: "result_summarize",
        kind: Kind::Results,
        arguments: &[("path", Type::Text, REQUIRED)],
    },
    Tool {
        name: "case_new",
        kind: Kind::Create,
        arguments: &[
            ("app", Type::Text, REQUIRED),
            ("template", Type::Text, REQUIRED),
            ("path", Type::Text, REQUIRED),
            ("parameters", Type::Object, OPTIONAL),
        ],
    },
    Tool {
        name: "case_workflow",
        kind: Kind::Workflow,
        arguments: &[
            ("path", Type::Text, REQUIRED),
            ("sha256", Type::Text, REQUIRED),
            ("answers", Type::Object, OPTIONAL),
            ("workflow", Type::Text, OPTIONAL),
            ("write", Type::Switch, OPTIONAL),
            ("app", Type::Text, OPTIONAL),
        ],
    },
    Tool {
        name: "case_patch",
        kind: Kind::Change,
        arguments: &[
            ("path", Type::Text, REQUIRED),
            ("sha256", Type::Text, REQUIRED),
            ("patch", Type::Patch, REQUIRED),
            ("app", Type::Text, OPTIONAL),
        ],
    },
    Tool {
        name: "case_freeze",
        kind: Kind::Freeze,
        arguments: &[
            ("path", Type::Text, REQUIRED),
            ("sha256", Type::Text, REQUIRED),
            ("app", Type::Text, OPTIONAL),
        ],
    },
    Tool {
        name: ALLOW_EXPERIMENTAL,
        kind: Kind::AllowExperimental,
        arguments: &[
            ("path", Type::Text, REQUIRED),
            ("sha256", Type::Text, REQUIRED),
        ],
    },
];

/// A call that the table knows, with nothing in it that the table does not name.
#[derive(Debug, Clone)]
pub struct Call {
    pub tool: &'static Tool,
    pub arguments: Map<String, Value>,
}

impl Call {
    pub fn text(&self, name: &str) -> &str {
        self.arguments
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or("")
    }

    pub fn is_on(&self, name: &str) -> bool {
        self.arguments.get(name) == Some(&Value::Bool(true))
    }

    /// The same call gives the same text, in whatever order the agent wrote the arguments.
    pub fn signature(&self) -> String {
        format!(
            "{} {}",
            self.tool.name,
            sorted(&Value::Object(self.arguments.clone()))
        )
    }
}

fn sorted(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut parts: Vec<String> = map
                .iter()
                .map(|(name, value)| format!("{}:{}", Value::from(name.as_str()), sorted(value)))
                .collect();
            parts.sort();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(sorted).collect();
            format!("[{}]", parts.join(","))
        }
        other => other.to_string(),
    }
}

pub fn tool(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == name)
}

impl Tool {
    pub fn knows(&self, argument: &str) -> bool {
        self.arguments.iter().any(|(name, _, _)| *name == argument)
    }

    pub fn required(&self) -> impl Iterator<Item = &'static str> {
        self.arguments
            .iter()
            .filter(|(_, _, required)| *required)
            .map(|(name, _, _)| *name)
    }
}

/// Read a call. The error is a sentence for the agent.
pub fn read(name: &str, arguments: Option<&Value>) -> Result<Call, String> {
    let tool = tool(name).ok_or_else(|| {
        let names: Vec<&str> = TOOLS.iter().map(|tool| tool.name).collect();
        format!(
            "There is no such tool. The tools are: {}.",
            names.join(", ")
        )
    })?;
    let given = match arguments {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(given)) => given.clone(),
        Some(_) => return Err("The arguments have to be an object.".into()),
    };
    let mut arguments = Map::new();
    for (key, value) in given {
        let Some((_, kind, required)) = tool.arguments.iter().find(|(known, _, _)| *known == key)
        else {
            return Err(format!("{name} has no argument {key:?}."));
        };
        // Some clients write out the arguments that they leave empty.
        if value.is_null() && !required {
            continue;
        }
        check(name, &key, *kind, &value)?;
        arguments.insert(key, value);
    }
    if let Some(missing) = tool.required().find(|key| !arguments.contains_key(*key)) {
        return Err(format!("{name} needs the argument {missing:?}."));
    }
    Ok(Call { tool, arguments })
}

fn check(name: &str, key: &str, kind: Type, value: &Value) -> Result<(), String> {
    let (fits, expected) = match kind {
        Type::Text => (value.is_string(), "a text"),
        Type::Number => (value.is_u64(), "a whole number from 0"),
        Type::Switch => (value.is_boolean(), "true or false"),
        Type::Object => (value.is_object(), "an object"),
        Type::Patch => return check_patch(value),
    };
    if fits {
        Ok(())
    } else {
        Err(format!("{key:?} of {name} has to be {expected}."))
    }
}

fn check_patch(patch: &Value) -> Result<(), String> {
    const FORM: &str = "\"patch\" has to be a list of steps with \"op\" (add, remove, replace or \
                        test), \"path\" and, except for remove, \"value\".";
    let steps = patch
        .as_array()
        .filter(|steps| !steps.is_empty())
        .ok_or(FORM)?;
    for step in steps {
        let step = step.as_object().ok_or(FORM)?;
        let op = step.get("op").and_then(Value::as_str).ok_or(FORM)?;
        let known = ["add", "remove", "replace", "test"].contains(&op);
        let named = step.get("path").is_some_and(Value::is_string);
        let only = step
            .keys()
            .all(|key| ["op", "path", "value"].contains(&key.as_str()));
        if !known || !named || !only || (op != "remove") != step.contains_key("value") {
            return Err(FORM.into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_the_table_does_not_name_is_refused() {
        for (name, arguments) in [
            ("run_start", json!({})),
            ("cluster_plan", json!({})),
            ("cluster_submit", json!({"digest": "0"})),
            ("cluster_cancel", json!({"id": "a"})),
            ("apps_list", json!({"folder": "/"})),
            ("apps_list", json!([])),
            ("case_check", json!({})),
            ("case_check", json!({"path": null})),
            ("case_check", json!({"path": ["a.yaml"]})),
            (
                "app_describe",
                json!({"app": "a", "topic": "schema", "start": -1}),
            ),
            (
                "case_patch",
                json!({"path": "a", "sha256": "0", "patch": []}),
            ),
            (
                "case_patch",
                json!({"path": "a", "sha256": "0", "patch": [{"op": "move", "from": "/a", "path": "/b"}]}),
            ),
            (
                "case_patch",
                json!({"path": "a", "sha256": "0", "patch": [{"op": "add", "path": "/b", "value": 1, "note": "x"}]}),
            ),
            (
                "case_patch",
                json!({"path": "a", "sha256": "0", "patch": [{"op": "add", "path": "/b"}]}),
            ),
        ] {
            assert!(read(name, Some(&arguments)).is_err(), "{name} {arguments}");
        }
    }

    #[test]
    fn an_empty_optional_argument_counts_as_left_out() {
        let call = read("case_check", Some(&json!({"path": "a", "options": null}))).unwrap();
        assert_eq!(call.arguments, *json!({"path": "a"}).as_object().unwrap());
    }

    #[test]
    fn the_order_of_the_arguments_does_not_make_another_call() {
        let one = json!({"path": "a", "options": {"x": 1, "y": [{"a": 1, "b": 2}]}});
        let two = json!({"options": {"y": [{"b": 2, "a": 1}], "x": 1}, "path": "a"});
        let read = |arguments| read("case_check", Some(arguments)).unwrap().signature();
        assert_eq!(read(&one), read(&two));
    }
}
