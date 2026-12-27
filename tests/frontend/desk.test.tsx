import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vite-plus/test';

import type { Fill } from '../../resources/js/components/Account';
import Briefings, { type Briefing, newsQuestion, question } from '../../resources/js/components/Briefing';
import { Legend, lineTitle, marks } from '../../resources/js/components/Chart';
import type { Watch } from '../../resources/js/components/Desk';
import { type Post, PostList } from '../../resources/js/components/Posts';
import Watchlist, { find, place, Row } from '../../resources/js/components/Watchlist';
import { type Candle, price, type Quote, ticker } from '../../resources/js/markets';

vi.mock('@inertiajs/react', () => ({ router: {}, useHttp: vi.fn() }));

const plain = (html: string) => html.replaceAll('&#x27;', "'").replace(/<[^>]*>/g, '');
const watch: Watch = {
    currency: 'USD',
    currencies: ['GBP', 'USD', 'EUR'],
    coins: ['XBT', 'ETH'],
    commenting: true,
    canComment: true,
    canShowPosts: true,
    canPaint: true,
};
const bitcoin: Quote = {
    code: 'XBT',
    name: 'Bitcoin',
    available: true,
    price: 48377.7,
    open: 47004.6,
    high: 49918.9,
    low: 46858.8,
    change: 2.92,
    decimals: 1,
};

describe('markets', () => {
    const row = (more: Partial<Quote> = {}) =>
        plain(renderToStaticMarkup(<Row quote={{ ...bitcoin, ...more }} currency="USD" />));

    it("shows each coin's price, move and range, in words as well as colour", () => {
        expect(row()).toContain('BitcoinBTC$48,377.70');
        expect(row()).toContain('Up 2.9% today');
        expect(row()).toContain('Lowest today $46,858.80');
        expect(row({ change: -1.26 })).toContain('Down 1.3% today');
        expect(row({ change: -0.01 })).toContain('Level today');
    });

    it('says when a coin has no market or no price, without inventing one', () => {
        const none = { price: null, open: null, high: null, low: null, change: null };
        expect(row({ available: false, ...none })).toContain("Kraken doesn't sell it for US dollars");
        expect(row(none)).toContain('No price just now');
        expect(row(none)).not.toMatch(/\$|NaN|null/);
    });

    it('lets only full-access people change the currency and the list', () => {
        const list = (canChange: boolean) =>
            plain(
                renderToStaticMarkup(
                    <Watchlist
                        watch={watch}
                        quotes={[bitcoin]}
                        problem={null}
                        chosen="XBT"
                        canChange={canChange}
                        onChoose={vi.fn()}
                    />,
                ),
            );
        expect(list(true)).toContain('Prices in poundsGBP');
        expect(list(true)).toContain('Choose markets');
        expect(list(false)).toContain('Prices in US dollars');
        expect(list(false)).not.toMatch(/Choose markets|GBP/);
    });

    it('finds coins by name or by the code people know', () => {
        const all = [
            { code: 'XBT', name: 'Bitcoin' },
            { code: 'BCH', name: 'Bitcoin Cash' },
            { code: 'XDG', name: 'Dogecoin' },
        ];
        const codes = (text: string) => find(all, text).map((market) => market.code);
        expect(codes('')).toHaveLength(3);
        expect(codes(' btc ')).toEqual(['XBT']);
        expect(codes('cash bit')).toEqual(['BCH']);
        expect(codes('doge')).toEqual(['XDG']);
        expect(codes('zzz')).toEqual([]);
        expect(ticker('ETH')).toBe('ETH');
    });

    it('keeps every decimal of a tiny price and copes with a flat day', () => {
        expect(price(0.00000812, 'GBP', 8)).toBe('£0.00000812');
        expect(price(48377.7, 'USD', 1)).toBe('$48,377.70');
        expect([place(15, 10, 20), place(25, 10, 20), place(5, 5, 5)]).toEqual([50, 100, 50]);
    });
});

describe('chart', () => {
    const candles: Candle[] = [
        [1000, 1, 2, 0.5, 1.5, 10],
        [2000, 1.5, 3, 1, 2, 10],
    ];
    const fill = (time: number, side: string, origin: Fill['origin'] = null) => ({ time, side, origin }) as Fill;

    it("puts the person's trades on the candle they happened in", () => {
        const found = marks([fill(2500, 'sell'), fill(1999, 'buy'), fill(1000, 'buy'), fill(999, 'buy')], candles);
        expect(found.map(({ time, text, shape }) => [time, text, shape])).toEqual([
            [1000, 'You bought ×2', 'arrowUp'],
            [2000, 'You sold', 'arrowDown'],
        ]);
        expect(marks([fill(1000, 'buy')], [])).toEqual([]);
    });

    it('keeps automatic trades apart from the ones a person made', () => {
        const trades = [fill(1000, 'sell', 'stop-loss'), fill(1001, 'sell', 'outside'), fill(1002, 'sell', 'rule')];
        expect(marks(trades, candles).map(({ text }) => text)).toEqual(['Auto sold ×2', 'You sold']);
    });

    it('names the lines for waiting orders', () => {
        expect(lineTitle({ side: 'sell', kind: 'stop-loss-limit' })).toBe('Sell: stop-loss');
        expect(lineTitle({ side: 'sell', kind: 'take-profit' })).toBe('Sell: take profit');
        expect(lineTitle({ side: 'buy', kind: 'limit' })).toBe('Buy');
    });

    it('gives the figures of a candle in UK time, and whole days in UTC', () => {
        const legend = (interval: number) =>
            plain(
                renderToStaticMarkup(
                    <Legend
                        candle={[1781049600, 1, 2, 0.5, 1.5, 10]}
                        interval={interval}
                        show={(value) => price(value, 'GBP', 2)}
                        last
                    />,
                ),
            );
        expect(legend(60)).toContain('10 Jun, 01:00');
        expect(legend(60)).toContain('Open£1.00High£2.00Low£0.50Close£1.50');
        expect(legend(1440)).toContain('10 Jun 2026');
    });
});

describe('market assistant', () => {
    const now = 1781049600;
    const idea = {
        coin: 'XBT',
        title: 'Move your stop-loss up',
        detail: 'From $43,000.00 to $46,000.00.',
        why: 'It protects more.',
        risk: 'A brief dip could sell it.',
    };
    const briefing: Briefing = {
        id: 1,
        time: now - 60,
        mood: 'falling',
        headline: 'Bitcoin slipped back.',
        comment: 'It is 3% below its high today.',
        ideas: [],
        sentiment: { value: 13, label: 'Extreme Fear' },
        problem: null,
    };
    const quote = (name: string, change: number | null): Quote => ({
        code: name,
        name,
        available: change !== null,
        price: 100,
        open: 100,
        high: 100,
        low: 100,
        change,
        decimals: 2,
    });
    const quotes = [quote('Bitcoin', 2.94), quote('Ethereum', -0.8), quote('Solana', 0.01), quote('Oddcoin', null)];
    const panel = (briefings: Briefing[], more: Partial<Watch> = {}, canChange = true) =>
        renderToStaticMarkup(
            <Briefings
                watch={{ ...watch, ...more }}
                briefings={briefings}
                quotes={quotes}
                canChange={canChange}
                onAsk={vi.fn()}
                now={now}
            />,
        );

    it('treats nothing to do as a good answer', () => {
        const page = plain(panel([briefing]));
        for (const words of ['Falling', 'Bitcoin slipped back.', 'Nothing to do', "isn't financial advice"]) {
            expect(page).toContain(words);
        }
        expect(page).not.toContain('Ask about this');
    });

    it('gives the reason and the risk of every idea, and says who has to place it', () => {
        const page = plain(panel([{ ...briefing, ideas: [idea] }]));
        for (const words of [idea.title, idea.detail, idea.why, idea.risk, 'Risk:', 'Ask about this']) {
            expect(page).toContain(words);
        }
        expect(page).toContain("Breakwater can't place these");
        expect(page).not.toContain('Nothing to do');
        expect(question(idea)).toContain('From $43,000.00 to $46,000.00.');
        expect(question({ ...idea, why: 'x'.repeat(2000) })).toHaveLength(1000);
    });

    it('offers to check with other assistants, without telling them anything about the account', () => {
        const page = panel([{ ...briefing, headline: 'Your Bitcoin is covered.', ideas: [idea] }]);
        const sent = [...page.matchAll(/href="(https:\/\/(?:grok|chatgpt)\.com[^"]*)"/g)].map(([, link]) =>
            new URL(link.replaceAll('&amp;', '&')).searchParams.get('q'),
        );
        expect(sent).toEqual([newsQuestion(quotes), newsQuestion(quotes)]);
        expect(sent[0]).toContain('Bitcoin (up 2.9% today), Ethereum (down 0.8% today) and Solana (level today)?');
        expect(sent[0]).not.toMatch(/Oddcoin|covered|stop-loss|£|\$/);
        expect(newsQuestion([])).toContain('the main cryptocurrencies');
        expect(plain(panel([]))).toContain('Check with Grok');
    });

    it('credits the mood figure right beside it', () => {
        const page = panel([briefing]);
        expect(plain(page)).toContain('Fear &amp; Greed Index13, extreme fear');
        expect(page).toContain('href="https://alternative.me/crypto/fear-and-greed-index/"');
        expect(panel([{ ...briefing, sentiment: null }])).not.toContain('alternative.me');
    });

    it('hides ideas once prices have had time to move', () => {
        const old = { ...briefing, time: now - 3 * 3600, ideas: [idea] };
        const page = plain(panel([old]));
        expect(page).toContain('Written 3 hours ago');
        expect(page).toContain('A new comment is on its way.');
        expect(page).not.toMatch(/Move your stop-loss up|Nothing to do/);
        expect(plain(panel([old], { commenting: false }))).not.toContain('on its way');
    });

    it('keeps the last good comment when a check fails, and folds away older ones', () => {
        const failed = { ...briefing, id: 3, headline: '', comment: '', sentiment: null, problem: 'Claude is busy.' };
        const page = plain(panel([failed, briefing, { ...briefing, id: 0, headline: 'Quiet morning.' }]));
        expect(page).toContain("The last check didn't finish. Claude is busy.");
        expect(page).toContain('Bitcoin slipped back.');
        expect(page.indexOf('Earlier comments')).toBeLessThan(page.indexOf('Quiet morning.'));
    });

    it('says why there is nothing yet, and lets only full-access people pause it', () => {
        expect(plain(panel([]))).toContain('in a minute or two');
        expect(plain(panel([], { commenting: false }))).toContain('Comments are paused');
        expect(plain(panel([], { canComment: false }))).toContain('once Kraken and Claude are connected');
        expect(panel([])).toContain('Pause comments');
        expect(panel([], { commenting: false })).toContain('Start comments');
        expect(panel([], {}, false)).not.toContain('Pause comments');
        expect(panel([], { canComment: false })).not.toMatch(/Pause comments|Start comments/);
    });
});

describe('posts', () => {
    const post = (id: string): Post => ({
        id,
        time: 1_781_083_200,
        name: 'Example News',
        username: 'examplenews',
        picture: null,
        parts: [
            { text: 'Fees & <b>prices</b> ', link: null },
            { text: 'example.com/story', link: 'https://t.co/abc' },
        ],
    });
    const list = (posts: Post[] | null, more = {}) =>
        renderToStaticMarkup(<PostList posts={posts} connected failed={false} {...more} />);

    it('shows each post as written, with links to X', () => {
        const html = list([post('1')]);
        expect(html).toContain('Fees &amp; &lt;b&gt;prices&lt;/b&gt; ');
        expect(html).toContain('href="https://t.co/abc"');
        expect(html).toContain('href="https://x.com/examplenews"');
        expect(html).toContain('href="https://x.com/examplenews/status/1"');
        expect(plain(html)).toContain('10 Jun, 10:20 · View on X');
        expect(plain(html)).toContain('From news sites. Not advice.');
        expect(html).not.toContain('More posts');
    });

    it('folds away all but the newest three', () => {
        const [shown, folded] = list(['1', '2', '3', '4'].map(post)).split('More posts');
        expect(shown).toContain('/status/3"');
        expect(shown).not.toContain('/status/4"');
        expect(folded).toContain('/status/4"');
    });

    it('says why there are none', () => {
        expect(list(null, { connected: false })).toContain('once X is connected');
        expect(plain(list(null, { failed: true }))).toContain("X can't be reached just now.");
        expect(list([])).toContain('Nothing about your coins this week.');
    });
});
