# Skills

A skill is a folder with instructions for a kind of task, and often with the tools for it. The model always sees the name and the description of each skill, and loads the rest when a message needs it. So the instructions can be long without making every request longer.

`xlsx`, `docx` and `pptx` are built in. They tell the model how to make good [Office documents](documents.md). `edit-xlsx`, `edit-docx` and `edit-pptx` are for changes in a file that is there already, and `read-xlsx`, `read-docx` and `read-pptx` for a closer look at one.

## In the chat

The model decides by itself, and the chat shows the step as "Skill: xlsx". What it has loaded stays loaded in the conversation.

In the menu **Skills** below the message, or with `/xlsx` at the beginning of it, users can switch a skill on for a conversation. It is then loaded from the start, which helps with a model that does not find it by itself, and saves a step.

To do without skills, switch `skills` off in the menu **Tools**. The model then gets all tools at once.

## Your own skills

```
skills/
  monthly-report/
    SKILL.md
    references/style.md
```

```markdown
---
name: monthly-report
description: Writes our monthly report. Use it when the user wants a monthly report or its figures.
metadata:
  llama-chat-tools: docs__create_docx
---

# Monthly report

Make the report with the tool `docs__create_docx`. Its chapters are Result, Sales and Outlook.
Read `references/style.md` before you write.
```

```yaml
skills:
  path: /skills
```

Skills are read at the start, so restart llama-chat after a change. All users get them. One with the name of a built-in skill replaces it, and `skills.built_in: false` removes the built-in ones.

- **The description decides** whether the model loads the skill. Say what it does, when to use it, and when not.
- **Be brief.** The instructions stay in the conversation. Put what is needed only sometimes into files.
- **Skills are trusted like the config.** The model follows them, so only add those that you have read.

## Format

It is that of [Agent Skills](https://agentskills.io/specification), so skills from elsewhere work, too.

| Part | Rule |
|---|---|
| `name` | Required. That of the folder, up to 64 characters: `a-z`, `0-9` and single `-` between them |
| `description` | Required, up to 1024 characters |
| `metadata.llama-chat-tools` | The [tools](tools.md) of the skill, separated by spaces |
| Instructions | Markdown, up to 100 KB with everything above it |
| Other files | Texts up to 100 KB each, and up to 200 files. Others are left out, and the log says so |

If something is wrong, llama-chat does not start and says what. `chat-bff config check` finds the same. Unknown fields are only mentioned in the log. `allowed-tools` has no effect, because tools run without asking anyway.

**Scripts do not run.** The model can read the scripts of a skill, but llama-chat cannot run code.

## Tools of a skill

- The model gets a tool that belongs to a skill only after it has loaded the skill. If several skills have the same tool, one is enough.
- Tools that no skill names are always there.
- A skill is offered if at least one of its tools is there and switched on, or if it has none.
- The built-in skills need the MCP server of chat-docs under the name `docs`. With another name, they are not offered, and its tools are always there. Those that [change files](documents.md#changing-a-file) then do not work. With an older chat-docs, the skills for changes or for a closer look are missing, and the model makes a new file instead. Update both together.

When a skill brings tools, the engine reads the conversation once from the start, which can take a moment in a long one.

## API

For the web page, with its session cookie.

| Request | Meaning |
|---|---|
| `GET /api/skills` | `skills`, each with `name`, `description` and `usable`: whether its tools are there |

A conversation has `skills`, the names of those that are switched on. Up to 20, and names that do not exist are ignored.
