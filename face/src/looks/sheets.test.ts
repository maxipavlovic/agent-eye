import { describe, expect, it } from 'vitest';
import readme from '../../README.md?raw';
import ink from './ink/ink.css?raw';
import iris from './iris/iris.css?raw';

/** Every rule of a sheet as `where | selector list | declarations`: comments and imports gone, an `@media` giving its rules its condition. */
function rules(css: string): Array<{ where: string; selectors: string[]; body: string }> {
  const out: Array<{ where: string; selectors: string[]; body: string }> = [];
  const walk = (src: string, where: string) => {
    for (let i = 0; i < src.length;) {
      const open = src.indexOf('{', i);
      if (open < 0) break;
      const head = src.slice(i, open).trim().replace(/\s+/g, ' ');
      let depth = 1, j = open + 1;
      while (j < src.length && depth > 0) {
        if (src[j] === '{') depth++;
        else if (src[j] === '}') depth--;
        j++;
      }
      const body = src.slice(open + 1, j - 1);
      if (head.startsWith('@media')) walk(body, `${where}${head} `);
      else if (!head.startsWith('@')) out.push({ where, selectors: head.split(/,(?![^(]*\))/).map((x) => x.trim()), body: body.replace(/\s+/g, ' ').trim().replace(/;$/, '') });
      i = j;
    }
  };
  walk(css.replace(/\/\*[\s\S]*?\*\//g, '').replace(/@import[^;]*;/g, ''), '');
  return out;
}

const key = (r: { where: string; selectors: string[]; body: string }) => `${r.where}| ${r.selectors.join(', ')} | ${r.body}`;

/** The rules that both looks write word for word, each once. */
function same() {
  const iris_ = new Set(rules(iris).map(key));
  const seen = new Set<string>();
  return rules(ink).filter((r) => iris_.has(key(r)) && !seen.has(key(r)) && seen.add(key(r)));
}

/** The comment at the top of a sheet that names the rules both looks keep. */
const named = (css: string) => /\/\*\s*Rules both looks still say[\s\S]*?\*\//.exec(css)?.[0] ?? '';

describe('the rules both looks write word for word', () => {
  it('are each named in the comment at the top of both sheets, so a new identical pair is moved or named', () => {
    const missing = same().flatMap((r) => [['ink', ink], ['iris', iris]].flatMap(([look, css]) => r.selectors.filter((s) => !named(css!).includes(s)).map((s) => `${s} (${look}) is written in both looks and not named in the comment on top of the sheet`)));
    expect(missing).toEqual([]);
  });

  it('are as many as face/README.md says', () => {
    const says = /(\d+) rules are still written word for word in both looks/.exec(readme)?.[1];
    expect(Number(says)).toBe(same().length);
  });
});
