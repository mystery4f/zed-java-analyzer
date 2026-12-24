//! Zed extension for [java-analyzer](https://github.com/l0ng-ai/java-analyzer).
//!
//! Registers `java-analyzer lsp` as a Java language server and `java-analyzer dap` as a debug
//! adapter, and maps Java tasks (main class runnables) to launch configurations.

use serde_json::{Map, Value, json};
use zed_extension_api::{
    self as zed, DebugAdapterBinary, DebugTaskDefinition, Extension, LanguageServerId,
    StartDebuggingRequestArguments, StartDebuggingRequestArgumentsRequest, Worktree,
    register_extension,
};

const LANGUAGE_SERVER_ID: &str = "java-analyzer";
const DEBUG_ADAPTER_NAME: &str = "java-analyzer";
/// Set on runnable tasks by newer Java extension versions to tell which runnable a task belongs to.
const RUNNABLE_ENV: &str = "ZED_JAVA_RUNNABLE";

struct JavaAnalyzerExtension;

impl Extension for JavaAnalyzerExtension {
    fn new() -> Self {
        Self
    }

    fn language_server_command(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &Worktree,
    ) -> zed::Result<zed::Command> {
        if language_server_id.as_ref() != LANGUAGE_SERVER_ID {
            return Err(format!("Unknown language server: {language_server_id}"));
        }
        let command = worktree
            .which("java-analyzer")
            .ok_or_else(|| missing_binary_error("lsp.java-analyzer"))?;
        Ok(zed::Command {
            command,
            args: vec!["lsp".to_string()],
            env: Default::default(),
        })
    }

    fn get_dap_binary(
        &mut self,
        adapter_name: String,
        config: DebugTaskDefinition,
        user_provided_debug_adapter_path: Option<String>,
        worktree: &Worktree,
    ) -> zed_extension_api::Result<DebugAdapterBinary, String> {
        if adapter_name != DEBUG_ADAPTER_NAME {
            return Err(format!("Cannot create binary for adapter \"{adapter_name}\""));
        }
        let mut debug_config: Value = serde_json::from_str(&config.config)
            .map_err(|err| format!("Invalid JSON configuration: {err}"))?;
        normalize_config(&mut debug_config, &worktree.root_path())?;
        let request = request_kind(&debug_config)?;
        let command = user_provided_debug_adapter_path
            .filter(|path| !path.is_empty())
            .or_else(|| worktree.which("java-analyzer"))
            .ok_or_else(|| missing_binary_error("dap.java-analyzer"))?;
        Ok(DebugAdapterBinary {
            command: Some(command),
            arguments: vec!["dap".to_string()],
            cwd: Some(worktree.root_path()),
            envs: Vec::new(),
            connection: None,
            request_args: StartDebuggingRequestArguments {
                request,
                configuration: debug_config.to_string(),
            },
        })
    }

    fn dap_request_kind(
        &mut self,
        adapter_name: String,
        config: Value,
    ) -> Result<StartDebuggingRequestArgumentsRequest, String> {
        if adapter_name != DEBUG_ADAPTER_NAME {
            return Err(format!("Cannot create binary for adapter \"{adapter_name}\""));
        }
        request_kind(&config)
    }

    fn dap_locator_create_scenario(
        &mut self,
        _locator_name: String,
        build_task: zed::TaskTemplate,
        resolved_label: String,
        debug_adapter_name: String,
    ) -> Option<zed::DebugScenario> {
        if debug_adapter_name != DEBUG_ADAPTER_NAME {
            return None;
        }
        // Only main class runnables map to a launch configuration. JUnit test runnables need the
        // test classpath (and a JUnit console launcher on it), which this extension does not
        // compute yet.
        if !runs_main_class(&build_task) {
            return None;
        }
        Some(zed::DebugScenario {
            label: resolved_label,
            adapter: debug_adapter_name,
            build: None,
            config: json!({
                "request": "launch",
                "mainClass": "${ZED_CUSTOM_java_package_name:}.$ZED_CUSTOM_java_class_name",
                "projectRoot": "$ZED_WORKTREE_ROOT",
            })
            .to_string(),
            tcp_connection: None,
        })
    }

    fn dap_config_to_scenario(
        &mut self,
        config: zed::DebugConfig,
    ) -> zed::Result<zed::DebugScenario, String> {
        let zed::DebugRequest::Launch(launch) = config.request else {
            return Err(
                "java-analyzer attaches by JDWP port: add an attach entry to .zed/debug.json instead"
                    .to_string(),
            );
        };
        let main_class = launch.program.trim();
        if main_class.is_empty() {
            return Err("A Java launch configuration needs a main class".to_string());
        }
        let mut debug_config = Map::new();
        debug_config.insert("request".into(), json!("launch"));
        debug_config.insert("mainClass".into(), json!(main_class));
        debug_config.insert("projectRoot".into(), json!("$ZED_WORKTREE_ROOT"));
        if let Some(cwd) = launch.cwd {
            debug_config.insert("cwd".into(), json!(cwd));
        }
        if !launch.args.is_empty() {
            debug_config.insert("args".into(), json!(launch.args));
        }
        if !launch.envs.is_empty() {
            let env: Map<String, Value> = launch
                .envs
                .into_iter()
                .map(|(key, value)| (key, Value::String(value)))
                .collect();
            debug_config.insert("env".into(), Value::Object(env));
        }
        Ok(zed::DebugScenario {
            label: config.label,
            adapter: config.adapter,
            build: None,
            config: Value::Object(debug_config).to_string(),
            tcp_connection: None,
        })
    }
}

/// `launch` and `attach` requests both need a `request` key; Zed uses it to pick the DAP request.
fn request_kind(
    config: &Value,
) -> Result<StartDebuggingRequestArgumentsRequest, String> {
    match config.get("request") {
        Some(Value::String(request)) if request == "launch" => {
            Ok(StartDebuggingRequestArgumentsRequest::Launch)
        }
        Some(Value::String(request)) if request == "attach" => {
            Ok(StartDebuggingRequestArgumentsRequest::Attach)
        }
        Some(other) => Err(format!(
            "Unexpected value for `request` in the java-analyzer debug configuration: {other}"
        )),
        None => Err(
            "Missing `request` field in the java-analyzer debug configuration".to_string(),
        ),
    }
}

/// Fix up configuration values left over from Zed variable substitution before handing the
/// configuration to `java-analyzer dap`.
fn normalize_config(config: &mut Value, worktree_root: &str) -> Result<(), String> {
    let object = config
        .as_object_mut()
        .ok_or_else(|| "Debug configuration must be a JSON object".to_string())?;
    // `${ZED_CUSTOM_java_package_name:}.$ZED_CUSTOM_java_class_name` resolves to `.Main` for
    // classes in the default package.
    if let Some(Value::String(main_class)) = object.get_mut("mainClass") {
        if let Some(stripped) = main_class.strip_prefix('.') {
            *main_class = stripped.to_string();
        }
    }
    if !object.contains_key("projectRoot") {
        object.insert(
            "projectRoot".into(),
            Value::String(worktree_root.to_string()),
        );
    }
    Ok(())
}

/// Whether this task (from the Java extension's tasks or the user's tasks.json) runs a main class.
fn runs_main_class(task: &zed::TaskTemplate) -> bool {
    if let Some((_, kind)) = task.env.iter().find(|(key, _)| key == RUNNABLE_ENV) {
        return kind == "main";
    }
    let command_line = format!("{} {}", task.command, task.args.join(" "));
    if command_line.contains("zed-java-run.sh") {
        return true;
    }
    if command_line.contains("zed-java-test.sh") {
        return false;
    }
    task.label == "Run $ZED_CUSTOM_java_class_name"
        || task.label == "Run ${ZED_CUSTOM_java_class_name}"
}

fn missing_binary_error(settings_key: &str) -> String {
    format!(
        "java-analyzer not found: add it to PATH, or set `{settings_key}.binary.path` to the executable in Zed's settings.json"
    )
}

register_extension!(JavaAnalyzerExtension);
