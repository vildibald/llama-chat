/** Everything that Markdown can have, and what must not work. */
export const MARKDOWN = `# Title

Some **bold** text and \`code\`.

| Name | Amount |
|---|--:|
| Tea | 3 |

\`\`\`js
const answer = 42;
\`\`\`

<img src="/evil.png" onerror="document.title = 'hacked'">
<script>document.title = 'hacked'</script>

[bad](javascript:document.title='hacked') ![pixel](https://evil.example/pixel.png)
`;
