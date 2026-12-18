import { afterEach, describe, expect, it, vi } from 'vitest';

import { connectionKey, fetchPagesText, quoteIdent } from './db';

const query = vi.fn();
const client = { query } as never;

afterEach(() => query.mockReset());

describe('quoteIdent', () => {
  it('puts the name between quotes', () => {
    expect(quoteIdent('pages')).toBe('"pages"');
  });

  it('doubles a quote in the name', () => {
    expect(quoteIdent('my"table')).toBe('"my""table"');
  });
});

describe('connectionKey', () => {
  it('does not contain the password', () => {
    const settings = { host: 'db', port: 5432, database: 'pages', user: 'reader', password: 'x' };
    expect(connectionKey(settings)).toHaveLength(12);
  });
});

describe('fetchPagesText', () => {
  it('reads nothing without a page', async () => {
    const texts = await fetchPagesText(client, 'pages', 'text', []);
    expect(texts.size).toBe(0);
    expect(query).not.toHaveBeenCalled();
  });

  it('reads the parts in order', async () => {
    query.mockResolvedValue({
      rows: [
        { page_id: '1', content: 'Runbook\n---\nRestart the pod.' },
        { page_id: '1', content: 'Runbook\n---\nthe pod. Then read the log.' },
      ],
    });
    const texts = await fetchPagesText(client, 'pages', 'text', ['1']);
    expect(texts.get('1')).toBe('Restart the pod. Then read the log.');
  });

  it('keeps a page without a part number', async () => {
    query.mockResolvedValue({ rows: [{ page_id: '2', content: 'One part' }] });
    const texts = await fetchPagesText(client, 'pages', 'text', ['2']);
    expect(texts.get('2')).toBe('One part');
  });
});
