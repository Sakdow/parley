import { Client } from 'pg';

import { connect, countParts, fetchPagesText, findColumns, nearest, Part, PgSettings, readModel } from './db';

export interface SearchInput {
  settings: PgSettings;
  table: string;
  question: string;
  limit: number;
  embed: (question: string, model: string | null) => Promise<number[]>;
}

export interface CountInput {
  settings: PgSettings;
  table: string;
}

export type SearchHit = Part & { score: number };

async function inTable<T>(settings: PgSettings, use: (client: Client) => Promise<T>): Promise<T> {
  const client = await connect(settings);
  try {
    return await use(client);
  } finally {
    await client.end();
  }
}

function toHit(part: Part): SearchHit {
  return { ...part, score: 1 - part.distance };
}

export async function ready(settings: PgSettings): Promise<boolean> {
  return inTable(settings, async (client) => (await client.query('SELECT 1')).rowCount === 1);
}

export async function search(input: SearchInput): Promise<SearchHit[]> {
  const { settings, table, question } = input;
  const client = await connect(settings);
  const model = await readModel(client, table);
  const columns = await findColumns(client, table);
  const vector = await input.embed(question, model);

  const hits = (await nearest(client, table, vector, input.limit)).map(toHit);
  const ids = [...new Set(hits.map((hit) => hit.pageId))];

  const texts = await fetchPagesText(client, table, columns.text, ids);
  const whole = (hit: SearchHit) => texts.get(hit.pageId) ?? hit.text;
  return hits.map((hit) => ({ ...hit, text: whole(hit) }));
}

export async function count(input: CountInput): Promise<number> {
  return inTable(input.settings, (client) => countParts(client, input.table));
}
