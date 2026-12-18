import { Client } from 'pg';

import { quoteIdent } from './db';
import { withoutHeader } from './page';

const PART_SIZE = 1_200;

export interface Page {
  id: string;
  title: string;
  text: string;
  version: number;
}

/** Cuts a page at its titles. A part is never longer than `size`. */
export function cut(page: Page, size = PART_SIZE): string[] {
  const parts: string[] = [];
  let part = '';
  for (const block of page.text.split(/\n(?=#)/)) {
    if (part && part.length + block.length > size) {
      parts.push(part);
      part = '';
    }
    part += `${part ? '\n' : ''}${block}`;
  }
  return [...parts, part];
}

export async function known(client: Client, table: string): Promise<Map<string, number>> {
  const res = await client.query<{ id: string; version: string }>(
    `SELECT metadata->>'page_id' AS id, max(metadata->>'version') AS version
       FROM ${quoteIdent(table)}
      GROUP BY 1`,
  );
  return new Map(res.rows.map((row: any) => [row.id, Number(row.version)]));
}

export async function write(client: Client, table: string, page: Page, vectors: number[][]) {
  const parts = cut(page);
  await client.query(`DELETE FROM ${quoteIdent(table)} WHERE metadata->>'page_id' = $1`, [page.id]);
  for (const [index, text] of parts.entries()) {
    const metadata = { page_id: page.id, part: index, parts: parts.length, version: page.version };
    await client.query(
      `INSERT INTO ${quoteIdent(table)} (text, metadata, embedding) VALUES ($1, $2, $3)`,
      [text, metadata, JSON.stringify(vectors[index])],
    );
  }
}
