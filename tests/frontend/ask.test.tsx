import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vite-plus/test';

import Ask, { Conversation, explain, type Chat } from '../../resources/js/components/Ask';

vi.mock('@inertiajs/react', () => ({ Link: 'a', router: {}, useHttp: () => ({ processing: false }) }));

const chat = (more: Partial<Chat> = {}): Chat => ({
    conversation: null,
    messages: [],
    waiting: [],
    problem: null,
    ...more,
});
const html = (more: Partial<Chat> = {}, rest = {}) =>
    renderToStaticMarkup(
        <Conversation
            chat={chat(more)}
            asked={null}
            busy={false}
            answers={{}}
            canChange={true}
            onAsk={vi.fn()}
            onAnswer={vi.fn()}
            {...rest}
        />,
    ).replaceAll('&#x27;', "'");
const messages = [
    { id: 1, mine: true, text: 'Buy £40' },
    { id: 2, mine: false, text: 'Here it is.\n- <b>One</b> trade' },
];

describe('ask', () => {
    it('links to settings it has suggested, and only then', () => {
        const answer = { id: 1, mine: false, text: 'They are on your Trading page.' };
        expect(html({ messages: [{ ...answer, suggested: true }] })).toContain('href="/settings/live-bots/1"');
        expect(html({ messages: [{ ...answer, suggested: false }] })).not.toContain('/settings/live-bots');
    });

    it('starts with suggestions, and offers trading only to people who can trade', () => {
        expect(html()).toContain('How is my money doing?');
        expect(html()).toContain('Nothing is traded until you press Yes');
        expect(html()).toContain('Claude, an AI made by Anthropic');
        expect(html({}, { canChange: false })).not.toMatch(/practice money|trade with/);
    });

    it('lists where news came from under the answer, as links to the sites', () => {
        const sources = [
            { title: 'A <b>story</b>', url: 'https://www.example.com/fund' },
            { title: '', url: 'https://news.example.org/a' },
        ];
        const page = html({ messages: [{ id: 1, mine: false, text: 'A fund opened.', sources }] });
        expect(page).toContain('Where this came from');
        expect(page).toContain('href="https://www.example.com/fund" target="_blank" rel="noreferrer">A &lt;b&gt;story');
        expect(page).toContain('> example.com<');
        expect(page).toContain('>news.example.org</a></li>');
        expect(html({ messages })).not.toContain('Where this came from');
    });

    it('stays on the page while closed, out of reach, so it can slide in and out', () => {
        const page = renderToStaticMarkup(<Ask canChange />);
        expect(page).toMatch(/<section[^>]* inert=""[^>]*role="dialog"/);
        expect(page).toContain('aria-expanded="false"');
    });

    it('shows the chat as plain text, never as HTML', () => {
        const page = html({ messages });
        expect(page).toContain('Buy £40');
        expect(page).toContain('&lt;b&gt;One&lt;/b&gt;');
        expect(page).not.toContain('How is my money doing?');
    });

    it('says exactly what Yes will do and which money it uses', () => {
        const practice = html({ messages, waiting: [{ id: 'a', text: 'Buy with £40.', real: false }] });
        expect(practice).toContain('Practice money');
        expect(practice).toContain('Buy with £40.');
        expect(practice).toContain('Yes, do it');
        const real = html({ messages, waiting: [{ id: 'a', text: 'Sell it all.', real: true }] });
        expect(real).toContain('Real money');
        expect(real).toContain('button stop');
        expect(real).not.toContain('Practice money');
    });

    it('waits for an answer to each trade', () => {
        const waiting = [
            { id: 'a', text: 'First', real: false },
            { id: 'b', text: 'Second', real: false },
        ];
        const page = html({ messages, waiting }, { answers: { a: false } });
        expect(page).toContain('You chose No.');
        expect(page.match(/Yes, do it/g)).toHaveLength(1);
    });

    it('cannot be missed when a real order needs checking', () => {
        const warning = { id: 3, mine: false, text: 'Check this yourself on Kraken now.', warning: true };
        const page = html({ messages: [...messages, warning] });
        expect(page).toContain('role="alert"');
        expect(page).toContain('Warning</b><p>Check this yourself on Kraken now.</p>');
        expect(page).toContain('href="https://pro.kraken.com/"');
        expect(html({ messages })).not.toContain('Warning');
    });

    it('explains failures in plain words', () => {
        expect(explain(429, '{"message":"Try again later."}')).toBe('Try again later.');
        expect(explain(500, '{"message":"Server Error"}')).toContain('Something went wrong');
        expect(explain(502, '<html>Bad gateway</html>')).toContain('Something went wrong');
        expect(explain(401, '{"message":"Unauthenticated."}')).toContain('signed out');
    });
});
