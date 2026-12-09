(function () {
  "use strict";

  var header = document.querySelector(".site-header");
  var navToggle = document.getElementById("nav-toggle");
  var mobileMenu = document.getElementById("mobile-menu");

  function syncHeaderScroll() {
    if (!header) {
      return;
    }
    var scrolled = window.scrollY > 24 || (mobileMenu && !mobileMenu.hidden);
    header.setAttribute("data-scrolled", scrolled ? "true" : "false");
  }

  window.addEventListener("scroll", syncHeaderScroll, { passive: true });
  syncHeaderScroll();

  if (navToggle && mobileMenu) {
    navToggle.addEventListener("click", function () {
      var expanded = navToggle.getAttribute("aria-expanded") === "true";
      navToggle.setAttribute("aria-expanded", expanded ? "false" : "true");
      mobileMenu.hidden = expanded;
      syncHeaderScroll();
    });

    mobileMenu.querySelectorAll("a").forEach(function (link) {
      link.addEventListener("click", function () {
        navToggle.setAttribute("aria-expanded", "false");
        mobileMenu.hidden = true;
        syncHeaderScroll();
      });
    });

    document.addEventListener("keydown", function (event) {
      if (event.key === "Escape" && !mobileMenu.hidden) {
        navToggle.setAttribute("aria-expanded", "false");
        mobileMenu.hidden = true;
        syncHeaderScroll();
        navToggle.focus();
      }
    });
  }

  /* Scroll-spy active section link */
  var navLinks = Array.prototype.slice.call(document.querySelectorAll(".site-nav a[data-nav-target]"));
  if ("IntersectionObserver" in window && navLinks.length > 0) {
    var observed = navLinks.map(function (link) {
      return {
        id: link.getAttribute("data-nav-target"),
        link: link,
        el: document.getElementById(link.getAttribute("data-nav-target"))
      };
    }).filter(function (entry) { return Boolean(entry.el); });

    var spy = new IntersectionObserver(function (entries) {
      entries.forEach(function (entry) {
        if (entry.isIntersecting) {
          observed.forEach(function (item) {
            if (item.el === entry.target) {
              item.link.setAttribute("aria-current", "location");
            } else {
              item.link.removeAttribute("aria-current");
            }
          });
        }
      });
    }, { rootMargin: "-35% 0px -55% 0px", threshold: 0 });

    observed.forEach(function (item) {
      spy.observe(item.el);
    });
  }

  /* Safe DOM-based syntax highlighter (never uses innerHTML) */
  function appendToken(parent, text, cls) {
    if (!text) {
      return;
    }
    if (!cls) {
      parent.appendChild(document.createTextNode(text));
      return;
    }
    var span = document.createElement("span");
    span.className = cls;
    span.textContent = text;
    parent.appendChild(span);
  }

  function highlightLine(lineEl, line, mode) {
    var trimmed = line.trim();
    if (trimmed.indexOf("#") === 0 || trimmed.indexOf("<!--") === 0) {
      appendToken(lineEl, line, "tok-com");
      return;
    }

    if (mode === "json") {
      var jsonKeyMatch = line.match(/^(\s*)("[^"]+")(\s*:\s*)(.*)$/);
      if (jsonKeyMatch) {
        appendToken(lineEl, jsonKeyMatch[1], null);
        appendToken(lineEl, jsonKeyMatch[2], "tok-key");
        appendToken(lineEl, jsonKeyMatch[3], null);
        highlightValue(lineEl, jsonKeyMatch[4]);
        return;
      }
      highlightValue(lineEl, line);
      return;
    }

    if (mode === "toml" || mode === "yaml") {
      if (trimmed.indexOf("[") === 0) {
        appendToken(lineEl, line, "tok-key");
        return;
      }
      var kvMatch = mode === "toml"
        ? line.match(/^(\s*)([A-Za-z0-9_.-]+)(\s*=\s*)(.*)$/)
        : line.match(/^(\s*-?\s*)([A-Za-z0-9_.-]+)(\s*:\s*)(.*)$/);
      if (kvMatch) {
        appendToken(lineEl, kvMatch[1], null);
        appendToken(lineEl, kvMatch[2], "tok-key");
        appendToken(lineEl, kvMatch[3], null);
        highlightValue(lineEl, kvMatch[4]);
        return;
      }
    }

    appendToken(lineEl, line, null);
  }

  function highlightValue(parent, text) {
    var re = /("[^"]*"|\btrue\b|\bfalse\b|\b\d+\b)/g;
    var lastIndex = 0;
    var match;
    while ((match = re.exec(text)) !== null) {
      if (match.index > lastIndex) {
        appendToken(parent, text.slice(lastIndex, match.index), null);
      }
      var token = match[0];
      var cls = token.charAt(0) === "\"" ? "tok-str" : "tok-num";
      appendToken(parent, token, cls);
      lastIndex = re.lastIndex;
    }
    if (lastIndex < text.length) {
      appendToken(parent, text.slice(lastIndex), null);
    }
  }

  function renderCode(el, text, mode) {
    if (!el) {
      return;
    }
    while (el.firstChild) {
      el.removeChild(el.firstChild);
    }
    var lines = text.split("\n");
    lines.forEach(function (line, idx) {
      highlightLine(el, line, mode);
      if (idx < lines.length - 1) {
        el.appendChild(document.createTextNode("\n"));
      }
    });
  }

  /* Workbench Data: 3 Canonical Sources x 6 Targets (<= 52 chars per line) */
  var wbSources = {
    "base-toml": {
      path: ".base/base.toml",
      kind: "Shared project settings",
      mode: "toml",
      code: [
        "version = 3",
        "requires-base = \">=2.0.0, <3.0.0\"",
        "default_branch = \"main\"",
        "targets = [",
        "  \"claude\", \"codex\", \"copilot\",",
        "  \"cursor\", \"gemini\", \"antigravity\"",
        "]",
        "",
        "[[gates]]",
        "id = \"plan-approval\"",
        "kind = \"stage-approval\"",
        "satisfied-by = \"approvals/plan-approval.md\"",
        "",
        "[security]",
        "deny-read-paths = [\".env\", \".env.*\", \"**/*.key\"]",
        "deny-commands = [[\"terraform\", \"apply\"]]"
      ].join("\n"),
      targets: {
        claude: {
          path: ".claude/settings.json",
          surface: "Hook configuration",
          fidelity: "Auto-checked",
          hash: "sha256: 05570546",
          mode: "json",
          note: "Generates PreToolUse and PostToolUse hooks in .claude/settings.json so blocked commands stop before running.",
          code: [
            "{",
            "  \"hooks\": {",
            "    \"PreToolUse\": [{",
            "      \"hooks\": [{",
            "        \"type\": \"command\",",
            "        \"command\": \"base\",",
            "        \"args\": [",
            "          \"__hook\", \"pre-tool\",",
            "          \"--target\", \"claude\",",
            "          \"--default-branch\", \"main\"",
            "        ],",
            "        \"timeout\": 10",
            "      }]",
            "    }]",
            "  }",
            "}"
          ].join("\n")
        },
        codex: {
          path: ".codex/hooks.json",
          surface: "Hook configuration",
          fidelity: "Auto-checked",
          hash: "sha256: d60b0f97",
          mode: "json",
          note: "Writes PreToolUse and PostToolUse hooks into .codex/hooks.json with cross-platform fail-closed wrappers.",
          code: [
            "{",
            "  \"hooks\": {",
            "    \"PreToolUse\": [{",
            "      \"matcher\": \"^(?:Bash)$\",",
            "      \"hooks\": [{",
            "        \"type\": \"command\",",
            "        \"command\": \"base __hook pre-tool --target codex\",",
            "        \"timeout\": 10",
            "      }]",
            "    }]",
            "  }",
            "}"
          ].join("\n")
        },
        copilot: {
          path: ".github/hooks/base.json",
          surface: "Repository hooks",
          fidelity: "Auto-checked",
          hash: "sha256: ff2d367b",
          mode: "json",
          note: "Generates Copilot CLI and cloud hooks with matching Bash and PowerShell safety commands.",
          code: [
            "{",
            "  \"disableAllHooks\": false,",
            "  \"hooks\": {",
            "    \"PreToolUse\": [{",
            "      \"matcher\": \"^(?:Bash|Edit|read_file)$\",",
            "      \"bash\": \"base __hook pre-tool --target copilot\",",
            "      \"powershell\": \"base __hook pre-tool --target copilot\",",
            "      \"timeoutSec\": 10,",
            "      \"type\": \"command\"",
            "    }]",
            "  }",
            "}"
          ].join("\n")
        },
        cursor: {
          path: ".cursor/hooks.json",
          surface: "Shell hook config",
          fidelity: "Shell only",
          hash: "sha256: 23c5325c",
          mode: "json",
          note: "Reports Shell only honestly because Cursor hooks check shell commands rather than direct editor file reads.",
          code: [
            "{",
            "  \"version\": 1,",
            "  \"hooks\": {",
            "    \"sessionStart\": [{",
            "      \"command\": \"base __hook policy session-context\"",
            "    }],",
            "    \"beforeShellExecution\": [{",
            "      \"command\": \"base __hook pre-tool --target cursor\",",
            "      \"failClosed\": true,",
            "      \"timeout\": 10",
            "    }]",
            "  }",
            "}"
          ].join("\n")
        },
        gemini: {
          path: ".gemini/settings.json",
          surface: "Hooks and context",
          fidelity: "Auto-checked",
          hash: "sha256: 72c46448",
          mode: "json",
          note: "Loads shared AGENTS.md via context.fileName and wires BeforeTool and AfterTool checks with millisecond timeouts.",
          code: [
            "{",
            "  \"context\": {",
            "    \"fileName\": [\"AGENTS.md\", \"GEMINI.md\"]",
            "  },",
            "  \"hooks\": {",
            "    \"BeforeTool\": [{",
            "      \"hooks\": [{",
            "        \"name\": \"base-gates\",",
            "        \"type\": \"command\",",
            "        \"command\": \"base __hook pre-tool --target gemini\",",
            "        \"timeout\": 10000",
            "      }]",
            "    }]",
            "  }",
            "}"
          ].join("\n")
        },
        antigravity: {
          path: ".agents/hooks.json",
          surface: "Workspace hooks",
          fidelity: "Auto-checked",
          hash: "sha256: 86eb9465",
          mode: "json",
          note: "Writes PreToolUse and PostToolUse checks matching run_command, edit_file, read_file, and MCP tool calls.",
          code: [
            "{",
            "  \"base\": {",
            "    \"PreToolUse\": [{",
            "      \"matcher\": \"^(?:run_command)$\",",
            "      \"hooks\": [{",
            "        \"type\": \"command\",",
            "        \"command\": \"base __hook pre-tool --target antigravity\",",
            "        \"timeout\": 10",
            "      }]",
            "    }]",
            "  }",
            "}"
          ].join("\n")
        }
      }
    },
    "scoped-rule": {
      path: ".base/canon/rules/api-safety.md",
      kind: "Folder-specific rule",
      mode: "yaml",
      code: [
        "---",
        "id: api-safety",
        "description: Safe API route handlers.",
        "paths:",
        "  - \"src/api/**/*.ts\"",
        "  - \"src/routes/**/*.ts\"",
        "---",
        "",
        "- Validate all inputs at the route boundary.",
        "- Never build SQL with raw string joins.",
        "- Keep stack traces out of HTTP errors."
      ].join("\n"),
      targets: {
        claude: {
          path: ".claude/rules/api-safety.md",
          surface: "Native folder rule",
          fidelity: "Native",
          hash: "sha256: 48b1c90a",
          mode: "yaml",
          note: "Emits a native Claude Code folder rule with paths frontmatter preserved.",
          code: [
            "---",
            "paths:",
            "  - \"src/api/**/*.ts\"",
            "  - \"src/routes/**/*.ts\"",
            "---",
            "",
            "<!-- generated by base sync -->",
            "- Validate all inputs at the route boundary.",
            "- Never build SQL with raw string joins.",
            "- Keep stack traces out of HTTP errors."
          ].join("\n")
        },
        codex: {
          path: "AGENTS.md",
          surface: "Shared AGENTS.md section",
          fidelity: "Written rule",
          hash: "sha256: 91d20e74",
          mode: "yaml",
          note: "Codex reads root AGENTS.md, so Base lists the folder paths clearly above the rule.",
          code: [
            "<!-- generated by base sync -->",
            "### API Safety",
            "Applies to: src/api/**/*.ts, src/routes/**/*.ts",
            "",
            "- Validate all inputs at the route boundary.",
            "- Never build SQL with raw string joins.",
            "- Keep stack traces out of HTTP errors."
          ].join("\n")
        },
        copilot: {
          path: ".github/instructions/api-safety.instructions.md",
          surface: "Native Copilot instruction",
          fidelity: "Native",
          hash: "sha256: 6a12f08e",
          mode: "yaml",
          note: "Converts canonical folder paths into GitHub Copilot applyTo instruction frontmatter.",
          code: [
            "---",
            "applyTo: \"src/api/**/*.ts,src/routes/**/*.ts\"",
            "---",
            "",
            "<!-- generated by base sync -->",
            "- Validate all inputs at the route boundary.",
            "- Never build SQL with raw string joins.",
            "- Keep stack traces out of HTTP errors."
          ].join("\n")
        },
        cursor: {
          path: ".cursor/rules/api-safety.mdc",
          surface: "Native Cursor .mdc rule",
          fidelity: "Native",
          hash: "sha256: 31e882b1",
          mode: "yaml",
          note: "Compiles folder paths into native Cursor globs frontmatter with alwaysApply: false.",
          code: [
            "---",
            "description: \"Safe API route handlers.\"",
            "globs:",
            "  - \"src/api/**/*.ts\"",
            "  - \"src/routes/**/*.ts\"",
            "alwaysApply: false",
            "---",
            "",
            "- Validate all inputs at the route boundary.",
            "- Never build SQL with raw string joins."
          ].join("\n")
        },
        gemini: {
          path: "AGENTS.md",
          surface: "Shared AGENTS.md section",
          fidelity: "Written rule",
          hash: "sha256: 91d20e74",
          mode: "yaml",
          note: "Gemini CLI shares AGENTS.md without duplicate files and preserves folder scope as a written heading.",
          code: [
            "<!-- generated by base sync -->",
            "### API Safety",
            "Applies to: src/api/**/*.ts, src/routes/**/*.ts",
            "",
            "- Validate all inputs at the route boundary.",
            "- Never build SQL with raw string joins.",
            "- Keep stack traces out of HTTP errors."
          ].join("\n")
        },
        antigravity: {
          path: "AGENTS.md",
          surface: "Shared AGENTS.md section",
          fidelity: "Written rule",
          hash: "sha256: 91d20e74",
          mode: "yaml",
          note: "Antigravity shares AGENTS.md across the workspace and keeps folder paths visible in plain text.",
          code: [
            "<!-- generated by base sync -->",
            "### API Safety",
            "Applies to: src/api/**/*.ts, src/routes/**/*.ts",
            "",
            "- Validate all inputs at the route boundary.",
            "- Never build SQL with raw string joins.",
            "- Keep stack traces out of HTTP errors."
          ].join("\n")
        }
      }
    },
    verifier: {
      path: ".base/canon/verifiers/base.md",
      kind: "Required test checks",
      mode: "yaml",
      code: [
        "---",
        "id: base",
        "description: Format, lint, tests, and sync checks.",
        "checks:",
        "  - id: format",
        "    run: [\"cargo\", \"fmt\", \"--check\"]",
        "    timeout-seconds: 120",
        "  - id: clippy",
        "    run: [\"cargo\", \"clippy\", \"--\", \"-D\", \"warnings\"]",
        "    timeout-seconds: 300",
        "  - id: generated-surfaces",
        "    run: [\"base\", \"sync\", \"--check\"]",
        "    timeout-seconds: 300",
        "---"
      ].join("\n"),
      targets: {
        claude: {
          path: "CLAUDE.md",
          surface: "Check instructions",
          fidelity: "Checks",
          hash: "sha256: 59c03b14",
          mode: "yaml",
          note: "Writes base verify instructions into CLAUDE.md. Missing tools report inconclusive instead of passing.",
          code: [
            "## Required checks",
            "",
            "- Run `base verify base` before finishing work.",
            "- Checks run with timeouts in isolated groups.",
            "- Missing tools report `inconclusive`, never pass."
          ].join("\n")
        },
        codex: {
          path: "AGENTS.md",
          surface: "Check instructions",
          fidelity: "Checks",
          hash: "sha256: 74a29f01",
          mode: "yaml",
          note: "Adds required check instructions to AGENTS.md and saves signed receipts via base verify --sign.",
          code: [
            "## Required checks",
            "",
            "- Run `base verify base` before finishing work.",
            "- Pass `--run <slug> --sign` for signed receipts.",
            "- Missing tools report `inconclusive`, never pass."
          ].join("\n")
        },
        copilot: {
          path: ".github/copilot-instructions.md",
          surface: "Check instructions",
          fidelity: "Checks",
          hash: "sha256: 1b76662e",
          mode: "yaml",
          note: "Places required check steps inside .github/copilot-instructions.md for Copilot CLI and VS Code.",
          code: [
            "## Required checks",
            "",
            "- Run `base verify base` before requesting review.",
            "- Missing tools report `inconclusive`, never pass."
          ].join("\n")
        },
        cursor: {
          path: ".cursor/rules/base.mdc",
          surface: "Check instructions",
          fidelity: "Checks",
          hash: "sha256: df256728",
          mode: "yaml",
          note: "Embeds required checks inside Cursor rules so agents verify work before marking tasks done.",
          code: [
            "## Required checks",
            "",
            "- Run `base verify base` before marking done.",
            "- Output and exit codes save to `.base/runs/`."
          ].join("\n")
        },
        gemini: {
          path: "AGENTS.md",
          surface: "Check instructions",
          fidelity: "Checks",
          hash: "sha256: 74a29f01",
          mode: "yaml",
          note: "Loaded by Gemini CLI via .gemini/settings.json without creating duplicate instruction files.",
          code: [
            "## Required checks",
            "",
            "- Run `base verify base` before finishing work.",
            "- Signed receipts record git HEAD and sequence."
          ].join("\n")
        },
        antigravity: {
          path: "AGENTS.md",
          surface: "Check instructions",
          fidelity: "Checks",
          hash: "sha256: 74a29f01",
          mode: "yaml",
          note: "Renders required check instructions into shared AGENTS.md alongside .agents/hooks.json.",
          code: [
            "## Required checks",
            "",
            "- Run `base verify base` before finishing work.",
            "- Required before moving work items to `done`."
          ].join("\n")
        }
      }
    }
  };

  var currentWbSource = "base-toml";
  var currentWbTarget = "claude";

  function renderWorkbench() {
    var src = wbSources[currentWbSource];
    var tgt = src.targets[currentWbTarget];
    if (!src || !tgt) {
      return;
    }
    document.getElementById("wb-source-path").textContent = src.path;
    document.getElementById("wb-source-kind").textContent = src.kind;
    renderCode(document.getElementById("wb-source-code"), src.code, src.mode);

    document.getElementById("wb-target-path").textContent = tgt.path;
    document.getElementById("wb-target-surface").textContent = tgt.surface;
    renderCode(document.getElementById("wb-target-code"), tgt.code, tgt.mode);

    document.getElementById("wb-fidelity").textContent = tgt.fidelity;
    document.getElementById("wb-lock-hash").textContent = tgt.hash;
    document.getElementById("wb-note").textContent = tgt.note;
  }

  function bindTablist(attrName, onSelect) {
    var lists = document.querySelectorAll("[data-tablist='" + attrName + "']");
    lists.forEach(function (list) {
      var tabs = Array.prototype.slice.call(list.querySelectorAll("[role='tab']"));
      tabs.forEach(function (tab, index) {
        tab.addEventListener("click", function () {
          tabs.forEach(function (t) {
            t.setAttribute("aria-selected", "false");
          });
          tab.setAttribute("aria-selected", "true");
          onSelect(tab);
        });
        tab.addEventListener("keydown", function (event) {
          var nextIdx = index;
          if (event.key === "ArrowRight" || event.key === "ArrowDown") {
            nextIdx = (index + 1) % tabs.length;
          } else if (event.key === "ArrowLeft" || event.key === "ArrowUp") {
            nextIdx = (index - 1 + tabs.length) % tabs.length;
          } else {
            return;
          }
          event.preventDefault();
          tabs[nextIdx].focus();
          tabs[nextIdx].click();
        });
      });
    });
  }

  bindTablist("wb-source", function (tab) {
    currentWbSource = tab.getAttribute("data-wb-source") || "base-toml";
    renderWorkbench();
  });

  bindTablist("wb-target", function (tab) {
    currentWbTarget = tab.getAttribute("data-wb-target") || "claude";
    renderWorkbench();
  });

  renderWorkbench();

  /* Guardrail Simulator */
  var simScenarios = {
    "push-main": {
      command: "git push origin main",
      capability: "git.push",
      decision: "deny",
      outcomeLabel: "Blocked",
      outcomeClass: "status-deny",
      reason: "Blocked: direct push to main is off.",
      explain: "Base checks branch names, HEAD aliases, and shell wrappers before running git so agents cannot push straight to your default branch.",
      tools: {
        claude: { event: "PreToolUse", tool: "Bash", coverage: "Full hook", coverageClass: "status-native" },
        codex: { event: "PreToolUse", tool: "Bash", coverage: "Full hook", coverageClass: "status-native" },
        copilot: { event: "PreToolUse", tool: "Bash", coverage: "Full hook", coverageClass: "status-native" },
        cursor: { event: "beforeShellExecution", tool: "Shell", coverage: "Full hook", coverageClass: "status-native" },
        gemini: { event: "BeforeTool", tool: "run_shell_command", coverage: "Full hook", coverageClass: "status-native" },
        antigravity: { event: "PreToolUse", tool: "run_command", coverage: "Full hook", coverageClass: "status-native" }
      }
    },
    "read-env": {
      command: "cat .env.production",
      capability: "fs.read",
      decision: "deny",
      outcomeLabel: "Blocked",
      outcomeClass: "status-deny",
      reason: "Blocked: .env.* is in deny-read-paths.",
      explain: "Secret-file rules normalize relative paths and traversal tricks. Because Cursor hooks only run on shell commands, direct IDE file reads report Shell only.",
      tools: {
        claude: { event: "PreToolUse", tool: "Read", coverage: "Full hook", coverageClass: "status-native" },
        codex: { event: "PreToolUse", tool: "Bash", coverage: "Full hook", coverageClass: "status-native" },
        copilot: { event: "PreToolUse", tool: "read_file", coverage: "Full hook", coverageClass: "status-native" },
        cursor: { event: "beforeShellExecution", tool: "Shell only", coverage: "Shell only", coverageClass: "status-partial" },
        gemini: { event: "BeforeTool", tool: "read_file", coverage: "Full hook", coverageClass: "status-native" },
        antigravity: { event: "PreToolUse", tool: "read_file", coverage: "Full hook", coverageClass: "status-native" }
      }
    },
    terraform: {
      command: "env TF_IN_AUTOMATION=1 terraform apply",
      capability: "shell.exec",
      decision: "deny",
      outcomeLabel: "Blocked",
      outcomeClass: "status-deny",
      reason: "Blocked: terraform apply is on deny list.",
      explain: "Base strips env, sudo, and shell -c wrappers before matching commands, catching banned tools even inside chained shell lines.",
      tools: {
        claude: { event: "PreToolUse", tool: "Bash", coverage: "Full hook", coverageClass: "status-native" },
        codex: { event: "PreToolUse", tool: "Bash", coverage: "Full hook", coverageClass: "status-native" },
        copilot: { event: "PreToolUse", tool: "Bash", coverage: "Full hook", coverageClass: "status-native" },
        cursor: { event: "beforeShellExecution", tool: "Shell", coverage: "Full hook", coverageClass: "status-native" },
        gemini: { event: "BeforeTool", tool: "run_shell_command", coverage: "Full hook", coverageClass: "status-native" },
        antigravity: { event: "PreToolUse", tool: "run_command", coverage: "Full hook", coverageClass: "status-native" }
      }
    },
    "edit-gate": {
      command: "edit src/lib.rs (no approval yet)",
      capability: "fs.write",
      decision: "deny",
      outcomeLabel: "Blocked",
      outcomeClass: "status-deny",
      reason: "Blocked: waiting for plan-approval sign-off.",
      explain: "File edits stay locked until a reviewer approves the written plan and saves the matching sign-off file.",
      tools: {
        claude: { event: "PreToolUse", tool: "Edit", coverage: "Approval gate", coverageClass: "status-hybrid" },
        codex: { event: "PreToolUse", tool: "apply_patch", coverage: "Approval gate", coverageClass: "status-hybrid" },
        copilot: { event: "PreToolUse", tool: "Edit", coverage: "Approval gate", coverageClass: "status-hybrid" },
        cursor: { event: "beforeShellExecution", tool: "Shell only", coverage: "Shell only", coverageClass: "status-partial" },
        gemini: { event: "BeforeTool", tool: "replace", coverage: "Approval gate", coverageClass: "status-hybrid" },
        antigravity: { event: "PreToolUse", tool: "edit_file", coverage: "Approval gate", coverageClass: "status-hybrid" }
      }
    },
    "cargo-test": {
      command: "cargo test --all-targets",
      capability: "shell.exec",
      decision: "allow",
      outcomeLabel: "Allowed",
      outcomeClass: "status-native",
      reason: "Allowed under repository policy.",
      explain: "Permitted actions pass straight through in native hook JSON and append a secret-free event to the session activity log.",
      tools: {
        claude: { event: "PreToolUse", tool: "Bash", coverage: "Full hook", coverageClass: "status-native" },
        codex: { event: "PreToolUse", tool: "Bash", coverage: "Full hook", coverageClass: "status-native" },
        copilot: { event: "PreToolUse", tool: "Bash", coverage: "Full hook", coverageClass: "status-native" },
        cursor: { event: "beforeShellExecution", tool: "Shell", coverage: "Full hook", coverageClass: "status-native" },
        gemini: { event: "BeforeTool", tool: "run_shell_command", coverage: "Full hook", coverageClass: "status-native" },
        antigravity: { event: "PreToolUse", tool: "run_command", coverage: "Full hook", coverageClass: "status-native" }
      }
    }
  };

  var currentSimScenario = "push-main";
  var simSelect = document.getElementById("sim-target");

  function buildTargetPayload(target, decision, reason) {
    if (target === "claude" || target === "codex") {
      return JSON.stringify({
        hookSpecificOutput: {
          hookEventName: "PreToolUse",
          permissionDecision: decision,
          permissionDecisionReason: reason
        }
      }, null, 2);
    }
    if (target === "copilot") {
      return JSON.stringify({
        permissionDecision: decision,
        permissionDecisionReason: reason
      }, null, 2);
    }
    if (target === "cursor") {
      return JSON.stringify({
        continue: decision === "allow",
        permission: decision,
        userMessage: reason,
        agentMessage: reason
      }, null, 2);
    }
    return JSON.stringify({
      decision: decision,
      reason: reason
    }, null, 2);
  }

  function renderSimulator() {
    var sc = simScenarios[currentSimScenario];
    var target = simSelect ? simSelect.value : "gemini";
    var info = sc.tools[target];
    if (!sc || !info) {
      return;
    }

    document.getElementById("sim-cmd").textContent = "base check --simulate --target " + target + " -- \"" + sc.command + "\"";
    document.getElementById("sim-event-tool").textContent = info.event + " / " + info.tool;

    var verdictEl = document.getElementById("sim-verdict");
    verdictEl.textContent = sc.outcomeLabel;
    verdictEl.className = "status-cell " + sc.outcomeClass;

    var fidEl = document.getElementById("sim-fidelity");
    fidEl.textContent = info.coverage;
    fidEl.className = "status-cell " + info.coverageClass;

    document.getElementById("sim-explain").textContent = sc.explain;
    renderCode(document.getElementById("sim-payload"), buildTargetPayload(target, sc.decision, sc.reason), "json");
    renderCode(document.getElementById("sim-observe"), JSON.stringify({
      ts: "2026-12-08T21:41:08Z",
      target: target,
      event: info.event,
      tool: info.tool,
      capability: sc.capability,
      decision: sc.decision,
      secrets_redacted: true
    }, null, 2), "json");
  }

  bindTablist("sim-scenario", function (tab) {
    currentSimScenario = tab.getAttribute("data-sim-scenario") || "push-main";
    renderSimulator();
  });

  if (simSelect) {
    simSelect.addEventListener("change", renderSimulator);
  }
  renderSimulator();

  /* Supported Tools Matrix Filter */
  var matrixRows = document.querySelectorAll("#matrix-body tr");
  bindTablist("matrix-filter", function (tab) {
    var filter = tab.getAttribute("data-matrix-filter") || "all";
    matrixRows.forEach(function (row) {
      var cat = row.getAttribute("data-cat");
      row.hidden = filter !== "all" && cat !== filter;
    });
  });

  /* Proof Chain Explorer */
  var proofStages = {
    verify: {
      cmd: "base verify base --run W-0049 --sign",
      artifact: "verifiers/base.dsse.json",
      summary: "Runs formatting, linting, tests, and sync checks with timeouts, then signs the passing result with the commit ID.",
      json: JSON.stringify({
        payloadType: "application/vnd.in-toto+json",
        predicate: {
          suite: "base",
          verdict: "pass",
          sequence: 42,
          gitHead: "17d68aafddba5323",
          suiteSha256: "29a8ac7c1076010b",
          issuerKeyId: "ed25519:ci-verifier-01"
        },
        signatures: [{ keyid: "ed25519:ci-verifier-01", sig: "MEUCIQDx9..." }]
      }, null, 2)
    },
    approve: {
      cmd: "base approve W-0049 plan-approval --sign",
      artifact: "approvals/plan-approval.dsse.json",
      summary: "Links a human reviewer's sign-off directly to the approved plan hash and passing check receipt.",
      json: JSON.stringify({
        payloadType: "application/vnd.in-toto+json",
        predicate: {
          run: "W-0049",
          gate: "plan-approval",
          decision: "approve",
          requestSha256: "8f31c4a2e0197b55",
          boundVerifier: "verifiers/base.dsse.json",
          approverKeyId: "ed25519:lead-reviewer"
        },
        signatures: [{ keyid: "ed25519:lead-reviewer", sig: "MEQCIH7aK..." }]
      }, null, 2)
    },
    attest: {
      cmd: "base attest create --run W-0049",
      artifact: "receipts/W-0049.dsse.json",
      summary: "Combines test verdicts, human sign-offs, and activity logs into one signed change receipt ready for offline CI checks.",
      json: JSON.stringify({
        payloadType: "application/vnd.in-toto+json",
        subject: [{
          name: "git-diff",
          digest: { sha256: "cc46c947eafe0e20" },
          algorithm: "base-diff-v1"
        }],
        predicate: {
          run: "W-0049",
          verifiers: ["base:pass"],
          approvals: ["plan-approval:approve"],
          observedToolCalls: 19
        }
      }, null, 2)
    },
    reconcile: {
      cmd: "base attest reconcile --fleet ./org",
      artifact: "fleet-reconciliation.json",
      summary: "Checks merged commits across one repo or an entire organization against signed receipts with zero hosted server.",
      json: JSON.stringify({
        scope: "fleet",
        repositories: 12,
        commitsAudited: 184,
        attestedCommits: 184,
        unattestedCommits: 0,
        branchRulesetDrift: "none",
        auditPosture: "verified"
      }, null, 2)
    }
  };

  function renderProofStage(stageKey) {
    var stage = proofStages[stageKey];
    if (!stage) {
      return;
    }
    document.getElementById("proof-cmd").textContent = stage.cmd;
    document.getElementById("proof-artifact").textContent = stage.artifact;
    document.getElementById("proof-summary").textContent = stage.summary;
    renderCode(document.getElementById("proof-json"), stage.json, "json");
  }

  bindTablist("proof-stage", function (tab) {
    renderProofStage(tab.getAttribute("data-proof-stage") || "verify");
  });
  renderProofStage("verify");

  /* Starter Packs & CI YAML */
  var packCatalog = {
    "security-review": {
      desc: "Threat-modeling checklists, secret-file blocking, and pre-merge security checks across all six coding tools.",
      includes: "Includes: threat-model skill, secret-path guards, pre-merge check suite, and signed pack manifest.",
      cmd: "base adopt security-review --from https://github.com/smithdak/base-packs.git --ref v1.2.0 --require-signed"
    },
    "soc2-delivery": {
      desc: "Change-control guardrails mapped to SOC 2 CC8.1 with required human sign-offs and signed audit receipts.",
      includes: "Includes: reviewer approval gate, signed check bindings, diff receipt creation, and audit log rules.",
      cmd: "base adopt soc2-delivery --from https://github.com/smithdak/base-packs.git --ref v1.2.0 --require-signed"
    },
    "pr-governance": {
      desc: "Consistent pull request review checklists, branch protection rules, and clear reviewer handoffs.",
      includes: "Includes: reviewer role, PR readiness workflow, main-branch protection, and GitHub ruleset checks.",
      cmd: "base adopt pr-governance --from https://github.com/smithdak/base-packs.git --ref v1.2.0 --require-signed"
    },
    "incident-response": {
      desc: "Calm triage workflows, live timeline notes, and strict guardrails against unsafe production commands.",
      includes: "Includes: incident-lead role, safety checks, blast-radius guards, and postmortem template.",
      cmd: "base adopt incident-response --from https://github.com/smithdak/base-packs.git --ref v1.2.0 --require-signed"
    },
    "release-checks": {
      desc: "Repeatable version bumps, changelog checks, checksum verification, and final release sign-off.",
      includes: "Includes: release-tag verifier, checksum checklist, staging pipeline, and release approval gate.",
      cmd: "base adopt release-engineering --from https://github.com/smithdak/base-packs.git --ref v1.2.0 --require-signed"
    }
  };

  function renderPack(packId) {
    var pack = packCatalog[packId];
    if (!pack) {
      return;
    }
    document.getElementById("pack-desc").textContent = pack.desc;
    document.getElementById("pack-includes").textContent = pack.includes;
    document.getElementById("pack-cmd").textContent = pack.cmd;
  }

  bindTablist("pack-select", function (tab) {
    renderPack(tab.getAttribute("data-pack") || "security-review");
  });
  renderPack("security-review");

  var ciYaml = [
    "- uses: smithdak/base@v2",
    "  with:",
    "    min-score: 80",
    "    doctor: true",
    "    upgrade-check: true",
    "    scm-check: true",
    "    verify-log: true",
    "    require-signed: true",
    "    public-key: ${{ vars.BASE_PUBLIC_KEY }}",
    "    report-path: base-scorecard.html",
    "    audit-packet-path: audit-packet.html",
    "    comment-pr: true"
  ].join("\n");
  renderCode(document.getElementById("ci-yaml"), ciYaml, "yaml");

  /* Install Tabs */
  var installCommands = {
    unix: "curl -fsSL https://raw.githubusercontent.com/smithdak/base/main/scripts/install.sh | sh",
    ps: "irm https://raw.githubusercontent.com/smithdak/base/main/scripts/install.ps1 | iex",
    brew: "brew install smithdak/tap/base",
    scoop: "scoop bucket add smithdak https://github.com/smithdak/homebrew-tap && scoop install smithdak/base",
    cargo: "cargo binstall --git https://github.com/smithdak/base base-cli",
    action: "- uses: smithdak/base@v2\n  with:\n    min-score: 80\n    verify-log: true\n    require-signed: true"
  };

  function renderInstall(key) {
    var target = document.getElementById("install-cmd");
    if (!target || !installCommands[key]) {
      return;
    }
    if (key === "action") {
      renderCode(target, installCommands[key], "yaml");
    } else {
      target.textContent = installCommands[key];
    }
  }

  bindTablist("install-tab", function (tab) {
    renderInstall(tab.getAttribute("data-install") || "unix");
  });
  renderInstall("unix");

  /* Copy Buttons */
  function fallbackCopy(text) {
    try {
      var ta = document.createElement("textarea");
      ta.value = text;
      ta.setAttribute("readonly", "");
      ta.style.position = "fixed";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.select();
      var ok = document.execCommand("copy");
      document.body.removeChild(ta);
      return ok;
    } catch (_) {
      return false;
    }
  }

  document.querySelectorAll(".copy-btn").forEach(function (btn) {
    btn.addEventListener("click", function () {
      var targetId = btn.getAttribute("data-copy-target");
      var codeEl = targetId ? document.getElementById(targetId) : null;
      var text = codeEl ? codeEl.textContent || "" : "";

      function showLabel(label) {
        btn.textContent = label;
        setTimeout(function () {
          btn.textContent = "Copy";
        }, 1600);
      }

      if (navigator.clipboard && window.isSecureContext) {
        navigator.clipboard.writeText(text).then(function () {
          showLabel("Copied");
        }).catch(function () {
          showLabel(fallbackCopy(text) ? "Copied" : "Select");
        });
      } else {
        showLabel(fallbackCopy(text) ? "Copied" : "Select");
      }
    });
  });
})();
