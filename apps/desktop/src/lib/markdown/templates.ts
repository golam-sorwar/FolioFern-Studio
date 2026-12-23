/** Beginnings for common documents. They are plain Markdown and can be changed like anything else. */
export interface Template {
  name: string;
  what: string;
  text: () => string;
}
const today = () => {
  const d = new Date(),
    two = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
};
export const templates: Template[] = [
  {
    name: 'Read me',
    what: 'What a project is, how to install and use it',
    text: () =>
      '# Project name\n\nOne sentence about what it does and for whom.\n\n## Install\n\n1. Download the latest version.\n2. Run the installer.\n\n## Use\n\n```sh\nproject --help\n```\n\n## Questions\n\nWrite to the people listed below.\n\n| Name | Task |\n| :--- | :--- |\n|      |      |\n',
  },
  {
    name: 'Meeting notes',
    what: 'People, topics, decisions and tasks',
    text: () =>
      `---\ntitle: Meeting\ndate: ${today()}\n---\n\n# Meeting\n\n**Present:** \n\n## Topics\n\n1. \n\n## Decisions\n\n- \n\n## Tasks\n\n- [ ] Task, person, date\n`,
  },
  {
    name: 'Report',
    what: 'Summary, contents, findings and sources',
    text: () =>
      `---\ntitle: Report\nauthor: \ndate: ${today()}\n---\n\n# Report\n\n## Summary\n\n\n## Background\n\n\n## Findings\n\n\nTable: Results {#tab:results}\n\n| Item | Value |\n| :--- | ----: |\n|      |       |\n\nThe numbers are in @tab:results.\n\n## Next steps\n\n- \n`,
  },
  {
    name: 'Decision',
    what: 'A question, the choices and why one was taken',
    text: () =>
      `# Decision: \n\n**Date:** ${today()}  \n**Status:** open\n\n## Question\n\n\n## Choices\n\n| Choice | For | Against |\n| :----- | :-- | :------ |\n|        |     |         |\n\n## Decision and reasons\n\n\n`,
  },
];
