/// <reference types="vite/client" />
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vite-plus/test';

import AutomaticProblems, { type AutomaticTrading } from '../../resources/js/components/Automatic';
import type { Sum } from '../../resources/js/components/Compare';
import NextCheck, { type Decision } from '../../resources/js/components/NextCheck';
import LostBefore from '../../resources/js/components/LostBefore';
import Protection, { Advised, type Plan } from '../../resources/js/components/Protection';
import { HowOften, Result, type Chances, type Past } from '../../resources/js/components/PastPrices';
import Trading, { All, Create, Live, One as OneBot, type Bot, type LiveBot } from '../../resources/js/pages/Trading';
import Holdings, { soFar, type Guard, type Holding } from '../../resources/js/components/Holdings';
import { AmountDetails, SignalDetails, SignalLevels } from '../../resources/js/components/Levels';
import Warnings from '../../resources/js/components/Warnings';
import VerdictOnPast, { type Verdict } from '../../resources/js/components/Verdict';
import Strategies, { Editor, Name, One } from '../../resources/js/pages/Strategies';
import BotPage, { type Props } from '../../resources/js/pages/LiveBot';
import {
    amountsFrom,
    average,
    botPage,
    buying,
    buyingBy,
    byHand,
    clash,
    describe as describeStrategy,
    differences,
    draftOf,
    limits,
    lossesToReach,
    rulesOf,
    selling,
    twin,
    withSignals,
    workedOut,
    type Draft,
    type ReadyMade,
    type Rules,
    type Signals,
    type Strategy,
} from '../../resources/js/trading';
import { warningAfter } from '../../resources/js/warning';
import server from '../../src/models/trader.rs?raw';

vi.mock('@inertiajs/react', () => ({
    Link: 'a',
    router: {},
    usePoll: () => {},
    useHttp: () => ({ transform: () => {}, get: async () => {}, post: async () => {} }),
}));

const rules: Rules = {
    currency: 'GBP',
    coins: ['XBT'],
    most_in_coins: 60,
    most_in_one: 30,
    biggest_buy: 10,
    most_a_day: 20,
    stop_loss: 8,
    max_loss: 20,
    average_days: 50,
    above_average: 1,
    calm: 15,
    dip: null,
    greed: 75,
    wait_hours: 24,
    second_look: true,
    below_average: 1,
    trail: null,
    take_profit: null,
    buy_needs: null,
    sell_needs: null,
};
/** As src/models/strategy.rs works them out. */
const signalsFrom = (loss: number): Signals => ({
    stop_loss: loss,
    take_profit: loss * 2,
    trail: loss > 40 ? null : Math.ceil(loss * 1.25),
    average_days: Math.min(200, Math.max(20, loss * 6 + 2)),
    above_average: 1,
    below_average: 1,
    calm: 15,
    greed: 75,
    dip: null,
    wait_hours: 24,
    second_look: true,
    buy_needs: null,
    sell_needs: null,
});
const dipsFrom = (loss: number): Signals => ({
    ...signalsFrom(loss),
    above_average: null,
    below_average: null,
    dip: 5,
});
const ready: ReadyMade = {
    styles: [
        { name: 'Careful', loss: 5, about: '' },
        { name: 'Balanced', loss: 8, about: '' },
        { name: 'Bold', loss: 12, about: '' },
    ],
    rise: Array.from({ length: 50 }, (_, i) => signalsFrom(i + 1)),
    dip: Array.from({ length: 50 }, (_, i) => dipsFrom(i + 1)),
};
const coins = [
    { code: 'XBT', name: 'Bitcoin' },
    { code: 'ETH', name: 'Ethereum' },
];
const props: Props = {
    colours: null,
    canChange: true,
    hasTwoFactor: true,
    bot: 1,
    bots: [{ id: 1, name: 'First bot', strategy: null }],
    rules,
    untouched: false,
    mostCash: null,
    waiting: null,
    suggestion: null,
    strategies: [],
    ready,
    using: null,
    fill: null,
    coins,
    buying: false,
    lostOut: false,
    halted: null,
    problem: null,
    started: false,
    holding: false,
    cap: 100,
    nextCheck: null,
    made: null,
};
const page = (changes: Partial<Props> = {}) => renderToStaticMarkup(<BotPage {...props} {...changes} />);

const words = (html: string) =>
    html
        .replace(/<span class="icon".*?<\/svg><\/span>/g, '')
        .replace(/<[^>]*>/g, ' ')
        .replace(/\s+/g, ' ')
        .replaceAll('&#x27;', "'")
        .trim();

describe('what a bot holds', () => {
    const bitcoin: Holding = {
        code: 'XBT',
        name: 'Bitcoin',
        units: '0.00024',
        since: 1_800_000_000,
        boughtAt: '£40,400.0',
        paid: 9.97,
        worth: 10.3,
    };
    const guard: Guard = {
        code: 'XBT',
        name: 'Bitcoin',
        stop: '£37,168.0',
        take: '£44,440.0',
        cancelled: false,
        leaving: false,
    };
    const say = (guards?: Guard[] | null, more: Partial<Holding> = {}) =>
        words(renderToStaticMarkup(<Holdings holding={[{ ...bitcoin, ...more }]} guards={guards} />));

    it('shows what it paid, what it is worth, and how it is doing', () => {
        const shown = say([guard]);
        for (const part of ['0.00024 Bitcoin', 'Paid £9.97', 'Worth now £10.30', 'Bought at £40,400.0', 'Up £0.33']) {
            expect(shown).toContain(part);
        }
        expect(say([guard], { worth: 9.5 })).toContain('Down £0.47');
        const unknown = say([guard], { worth: null });
        expect(unknown).toContain('Worth now Not known');
        expect(unknown).not.toMatch(/Up|Down/);
        expect(soFar([bitcoin, { ...bitcoin, worth: 9 }])).toBeCloseTo(-0.64);
        expect(soFar([bitcoin, { ...bitcoin, worth: null }])).toBeNull();
    });

    it('shows its stop-loss and take-profit, and warns when nothing on Kraken protects it', () => {
        const safe = say([guard]);
        expect(safe).toContain('Stop-loss on Kraken £37,168.0');
        expect(safe).toContain('Take-profit on Kraken £44,440.0');
        expect(safe).not.toContain('This website');
        expect(say([{ ...guard, take: null }])).toContain('Take-profit on Kraken None');
        expect(say([{ ...guard, stop: null, take: null }])).toContain(
            'No stop-loss is waiting on Kraken for Bitcoin yet',
        );
        expect(say([])).toContain('No stop-loss is waiting on Kraken for Bitcoin yet');
        expect(say([{ ...guard, stop: null, cancelled: true }])).toContain("Only this website's checks protect it now");
        // One left from coins that are the person's now doesn't protect these.
        const leaving = say([{ ...guard, leaving: true }]);
        expect(leaving).toContain('still being cancelled');
        expect(leaving).toContain('No stop-loss is waiting');
    });

    it('never says there is none when it could not look, or for practice money', () => {
        const unknown = say(null);
        expect(unknown).toContain("can't be shown just now");
        expect(unknown).not.toContain('No stop-loss is waiting');
        expect(say()).not.toContain('Kraken');
    });
});

/** What is under Advanced, for both halves. */
const advanced = (settings: Rules) => {
    const field = { draft: draftOf(settings), setDraft: () => {}, errors: {}, changes: [] };
    return renderToStaticMarkup(
        <>
            <AmountDetails {...field} />
            <SignalDetails {...field} />
        </>,
    );
};

/** The part of the Strategies page's form that says when to trade. */
const signals = (settings: Rules) =>
    renderToStaticMarkup(
        <SignalLevels
            styles={ready.styles}
            draft={draftOf(settings, ready)}
            setDraft={() => {}}
            errors={{}}
            changes={[]}
        />,
    );

describe('the settings form', () => {
    it('gives back exactly the settings it was given', () => {
        expect(rulesOf(draftOf(rules))).toEqual(rules);
        const others = { ...rules, dip: 7, calm: 23, trail: 4, take_profit: 30, greed: null, second_look: false };
        expect(rulesOf(draftOf(others))).toEqual(others);
    });

    it('counts triggers among the ones that are on', () => {
        const three = { ...rules, trail: 10, take_profit: 20 };
        const asking = { ...three, buy_needs: 2, sell_needs: 2 };
        expect(rulesOf(draftOf(asking))).toEqual(asking);
        // Two of two is all of them, and with one sell trigger there is nothing to count.
        const fewer = rulesOf({ ...draftOf(asking), on: { ...draftOf(asking).on, greed: false, trail: false } });
        expect(fewer).toMatchObject({ buy_needs: null, sell_needs: 2 });
        const one = draftOf({ ...rules, sell_needs: 2 });
        expect(rulesOf(one)?.sell_needs).toBeNull();

        const shown = advanced(asking);
        expect(shown).toContain('At least 2 of the 3 conditions must be met for buys to be enabled.');
        expect(shown).toContain('At least 2 of the 3 conditions must be met to trigger a sell.');
        expect(shown).toContain('Only the stop-loss waits on Kraken then.');
        expect(advanced(rules)).toContain('All conditions must be met for buys to be enabled.');
        expect(advanced(rules)).toContain('Any one condition triggers a sell.');
        expect(differences(three, asking, coins).map(({ text }) => text)).toEqual([
            'Buy triggers needed: all to any 2',
            'Sell triggers needed: any 1 to any 2',
        ]);
    });

    it('keeps crypto and fiat at 100 between them, and suggests a currency only at first', () => {
        const fiat = (html: string) => /id="fiat"[^>]*value="(\d+)"/.exec(html)?.[1];
        expect(fiat(advanced(rules))).toBe('40');
        expect(fiat(advanced({ ...rules, most_in_coins: 100 }))).toBe('0');
        const dollars = /<option value="USD" selected="">/;
        expect(page({ mostCash: 'USD', untouched: true })).toMatch(dollars);
        expect(page({ mostCash: 'USD' })).not.toMatch(dollars);
        expect(page({ mostCash: 'USD' })).toContain('Most of your free cash is in');
        expect(page({ mostCash: 'GBP' })).not.toContain('Most of your free cash');
    });

    it('waits until everything typed makes sense', () => {
        const typing = (key: 'biggest_buy' | 'calm' | 'dip', level: string) => {
            const draft = draftOf(rules);
            return rulesOf({ ...draft, levels: { ...draft.levels, [key]: level } });
        };
        for (const level of ['', ' ', '4', '10001', '12.5', 'ten']) {
            expect(typing('biggest_buy', level), level).toBeNull();
        }
        expect(typing('biggest_buy', '12')?.biggest_buy).toBe(12);
        expect(typing('calm', '1.75')).toBeNull();
        expect(typing('calm', '2.3')?.calm).toBe(23);
        // A signal that is off isn't used, whatever its box says.
        expect(typing('dip', '')?.dip).toBeNull();
        expect(rulesOf({ ...draftOf(rules), coins: [] })).toBeNull();
    });

    it('lists each change in words', () => {
        expect(differences(rules, rules, coins)).toEqual([]);
        const after = { ...rules, coins: ['XBT', 'ETH'], biggest_buy: 1500, calm: 20, greed: null, second_look: false };
        expect(differences(rules, after, coins).map(({ text }) => text)).toEqual([
            'Coins: Bitcoin to Bitcoin, Ethereum',
            'Max order: £10 to £1,500',
            "Today's move is at most: 1.5 times usual to 2 times usual",
            'Fear & Greed Index is at most: 75 to off',
            'The assistant can hold back a buy: on to off',
        ]);
    });

    it('allows the same range as the server', () => {
        for (const { key, min, max } of [...limits, average, ...buying, ...selling]) {
            const range = new RegExp(`between\\(([\\d_]+), ([\\d_]+)\\)[^\\n]*\\n\\s*pub ${key}:`).exec(server);
            const [low, high] = (range ?? []).slice(1).map((level) => Number(level.replaceAll('_', '')));
            const scale = key === 'calm' ? 10 : 1;
            expect([min * scale, max * scale], key).toEqual([low, high]);
        }
    });
});

describe("a live bot's page", () => {
    it('says it uses real money before it is switched on', () => {
        const off = page();
        expect(off).toContain('Automatic trading is off');
        expect(off).toContain('real money');
        expect(off).toContain('using up to £100.00 in total');
        expect(off).toContain('authenticator app');
        expect(off).not.toContain('Switch it off');
    });

    it('needs two-step sign-in and the server limit first', () => {
        const unready = page({ hasTwoFactor: false, cap: null });
        expect(unready).toContain('You need two-step sign-in to switch it on.');
        expect(unready).toContain('LIVE_MAX_GBP');
        expect(unready).not.toContain('one-time-code');
    });

    it('offers both ways to stop while it holds something', () => {
        expect(page({ buying: true })).toContain('Switch it off');
        const holding = page({ buying: true, holding: true });
        expect(holding).toContain('Stop buying');
        expect(holding).toContain('Stop, and leave the coins to me');
        expect(page({ holding: true })).toContain('It still sells what it bought');
    });

    it('asks for a check on Kraken before anything else when it has halted', () => {
        const halted = page({ halted: 'Kraken has no final answer for the last order', buying: true });
        expect(halted).toContain('I&#x27;ve checked');
        expect(halted.indexOf('Open Kraken')).toBeLessThan(halted.indexOf('has halted'));
        expect(halted).not.toContain('Switch it on');
    });

    it('shows riskier settings that are waiting', () => {
        const waiting = page({ waiting: { rules: { ...rules, biggest_buy: 15 }, at: 1_800_000_000 } });
        expect(waiting).toContain('Max order: £10 to £15');
        expect(waiting).toContain('Cancel these');
        expect(waiting).not.toContain('It buys nothing');
    });

    it('says it buys nothing while its only coin is being swapped', () => {
        const next = { rules: { ...rules, coins: ['ETH'] }, at: 1_800_000_000 };
        const waiting = page({ rules: { ...rules, coins: [] }, waiting: next });
        expect(waiting).toContain('Coins: none to Ethereum');
        expect(waiting).toContain('It buys nothing.');
        expect(waiting).toContain('Cancel these');
    });

    it('fills in what the assistant suggests, with its reasons, but saves nothing', () => {
        const suggestion = { id: 1, rules: { ...rules, max_loss: 15 }, reasons: { max_loss: 'You can spare £15.' } };
        const suggested = page({ suggestion });
        expect(suggested).toContain('Stop loss limit: £20 to £15');
        expect(suggested).toContain('You can spare £15.');
        expect(suggested).toMatch(/id="max_loss"[^>]*value="15"/);
        expect(suggested).toContain('Nothing changes until you save.');
        expect(suggested).toContain('Save settings');
        expect(suggested).toContain('No thanks');
        expect(page()).not.toContain('The assistant suggests');
    });

    it('lets a read-only person look but not change', () => {
        const viewer = page({ canChange: false, buying: true, holding: true, halted: 'Kraken is unsure' });
        for (const words of ['class="button stop"', 'Switch it on', 'Saved', 'I&#x27;ve checked']) {
            expect(viewer).not.toContain(words);
        }
        expect(viewer).toContain('<fieldset class="levels" disabled="">');
        expect(viewer).toContain('Next check-in');
    });

    it('shows when it trades, but leaves changing that to the Strategies page', () => {
        const strategies = [{ id: 1, name: 'Calm', signals: rules }];
        const shown = page({ strategies, using: 1 });
        expect(shown).toContain('Down 8%');
        expect(shown).toContain('Change it on the Strategies page');
        expect(shown).not.toContain('Pick a style');
        expect(shown).not.toContain('id="stop_loss"');
        expect(page({ strategies })).toContain('It follows no strategy now');
        // The whole of a suggestion is taken in one go, triggers and amounts together.
        const suggestion = { id: 1, rules: { ...rules, stop_loss: 5, max_loss: 15 }, reasons: {} };
        const suggested = page({ strategies, using: 1, suggestion });
        expect(suggested).toContain('Down 5%');
        expect(suggested).toMatch(/id="max_loss"[^>]*value="15"/);
        expect(suggested).toContain('changes both');
    });
});

describe('past prices', () => {
    const day = 86_400;
    const past: Past = {
        from: 0,
        to: 520 * day,
        start: 300e8,
        made: -1.42e8,
        worst_fall: 3.18e8,
        trades: 14,
        good: 5,
        still_open: 1,
        stopped: null,
        kept: 2.5e8,
        kept_worst_fall: 5.92e8,
        by_hour: false,
    };
    const shown = (more: Partial<Past> = {}) =>
        renderToStaticMarkup(<Result past={{ ...past, ...more }} rules={rules} />);

    it('shows a loss as plainly as a gain, beside simply keeping the coin', () => {
        const result = shown();
        for (const words of ['The last 17 months', 'Lost £1.42', 'Down £3.18 at worst', 'Made £2.50', '14 finished']) {
            expect(result).toContain(words);
        }
        expect(result).toContain('show what comes next');
    });

    it('puts the settings in use beside them', () => {
        expect(shown()).not.toContain('The ones you use now');
        const beside = renderToStaticMarkup(<Result past={past} now={{ ...past, made: -20e8 }} rules={rules} />);
        expect(beside).toMatch(/These settings.*Lost £1\.42.*The ones you use now.*Lost £20\.00/);
    });

    it('says when it stopped, or never bought', () => {
        expect(shown({ stopped: 300 * day })).toContain('reached your loss limit on');
        expect(shown({ trades: 0, still_open: 0 })).toContain('have bought anything');
    });

    it('says how often it could have bought, and which trigger held it back', () => {
        const often = (more: Partial<Chances>, changed: Partial<Rules> = {}) =>
            renderToStaticMarkup(
                <HowOften
                    chances={{
                        days: 500,
                        each: [
                            ['above_average', 250],
                            ['dip', 40],
                        ],
                        together: 4,
                        buys: 4,
                        ...more,
                    }}
                    rules={{ ...rules, ...changed }}
                />,
            );
        const rare = often({}, { dip: 10 });
        expect(rare).toContain('It could have bought on 4 of 500 days');
        expect(rare).toMatch(/Climbing<\/p><p>250 days.*On a dip<\/p><p>40 days.*All at once<\/p><p>4 days/);
        expect(rare).not.toContain('sold again at once');
        expect(rare).not.toContain('any of your coins');

        const missed = often({ buys: 1 }, { dip: 10, buy_needs: 1, coins: ['XBT', 'ETH'] });
        expect(missed).toContain('On 3 days it had enough reasons to buy, but would have sold again at once');
        expect(missed).toContain('any of your coins');
        const alone = often({ each: [['dip', 1]], together: 1, buys: 1 }, { above_average: null, dip: 10 });
        expect(alone).toContain('1 day<');
        expect(alone).not.toContain('at once');
    });

    it('gives a verdict in words, with the dates, the luck and the tries', () => {
        const verdict: Verdict = {
            answer: 'held_up',
            summary: 'This held up in our checks. It may still lose money.',
            reasons: ['It still made money with costs half as high again.'],
            past: { ...past, made: 12e8, from: 1_517_443_200, to: 1_583_020_800 },
            likely: [-3e8, 20e8],
            tries: 4,
            checks: null,
        };
        const result = renderToStaticMarkup(<VerdictOnPast verdict={verdict} />);
        for (const words of [
            'It may still lose money.',
            'from 1 February 2018 to 29 February 2020',
            'costs half as high again',
            'Made £12.00',
            'Anything from losing £3.00 to making £20.00',
            'Versions you have tried',
        ]) {
            expect(result).toContain(words);
        }
        expect(result).not.toMatch(/proven|passed|approved|score|badge/i);
    });
});

describe('the next check-in', () => {
    const greed: Sum = { icon: 'gauge', label: 'Fear & Greed', now: '80', sign: '>', limit: '75', from: 'The index.' };
    const decision = (action: Decision['action']): Decision => ({
        code: 'XBT',
        name: 'Bitcoin',
        action,
        amount: action === 'wait' ? null : '£10.00',
        reason: 'A reason.',
        sums: [],
        checks: [
            { name: 'Total loss', ok: true, needed: true, detail: 'Fine', sum: null },
            { name: 'Fear & Greed', ok: false, needed: true, detail: 'Too high', sum: greed },
        ],
    });
    const next = (action: Decision['action'], more: Partial<Parameters<typeof NextCheck>[0]> = {}) =>
        renderToStaticMarkup(
            <NextCheck
                seen={{
                    key: '',
                    outlook: {
                        decisions: [decision(action)],
                        delayed: false,
                        needsCode: false,
                        findings: [],
                        breakEven: '1.6%',
                    },
                    problem: null,
                    current: true,
                }}
                buying
                holding={false}
                changed={false}
                ready
                at={1_800_000_000}
                {...more}
            />,
        );

    it('only says it will trade when it really will', () => {
        expect(next('buy')).toContain('Buys £10.00');
        expect(next('buy', { buying: false })).toContain('Would buy £10.00');
        expect(next('buy', { buying: false })).toContain('only what it would do');
        expect(next('buy', { changed: true })).toContain('Would buy £10.00');
        expect(next('sell', { buying: false, holding: true })).toContain('Sells £10.00');
        expect(next('buy', { buying: false, holding: true })).toContain('Would buy £10.00');
        expect(next('wait')).toContain('1 of 2 checks');
    });

    it('shows figures in place of the reason when there are some', () => {
        const words = next('wait');
        expect(words).toContain('A reason.');
        const seen = {
            key: '',
            outlook: {
                decisions: [{ ...decision('wait'), sums: [greed] }],
                delayed: false,
                needsCode: false,
                findings: [],
                breakEven: '1.6%',
            },
            problem: null,
            current: true,
        };
        const figures = next('wait', { seen });
        expect(figures).not.toContain('A reason.');
        expect(figures).toContain('80 <span aria-hidden="true">&gt;</span>');
        expect(figures).toContain('is more than');
        expect(figures).toContain('aria-expanded="false"');
    });

    it('never passes off an old answer as a new one', () => {
        const seen = { key: '', outlook: null, problem: 'Kraken is busy.', current: true };
        expect(next('buy', { seen })).toContain('Kraken is busy.');
        const old = {
            ...seen,
            outlook: {
                decisions: [decision('buy')],
                delayed: false,
                needsCode: false,
                findings: [],
                breakEven: '1.6%',
            },
        };
        expect(next('buy', { seen: { ...old, problem: null, current: false } })).toContain('class="cards old"');
    });
});

describe('the front page', () => {
    const quiet: AutomaticTrading = {
        on: true,
        count: 1,
        lostOut: false,
        halted: null,
        problem: null,
        unchecked: [],
        waiting: [],
    };
    const front = (changes: Partial<AutomaticTrading>, canChange = true) =>
        renderToStaticMarkup(<AutomaticProblems automatic={{ ...quiet, ...changes }} canChange={canChange} />);
    const unchecked = [{ id: 1, time: 1_800_000_000, side: 'buy', name: 'Bitcoin', amount: '£9.97' }];

    it('says when riskier settings are waiting, and lets someone who can change things cancel them', () => {
        const waiting = [{ bot: 2, name: 'Dips', at: 1_800_000_000 }];
        expect(front({ waiting })).toContain('Riskier settings for “Dips” start');
        expect(front({ waiting })).toContain('Cancel these');
        expect(front({ waiting })).toContain('href="/settings/live-bots/2"');
        expect(front({ waiting }, false)).not.toContain('Cancel');
    });

    it('warns strongly after every automatic order until someone has checked it', () => {
        expect(front({})).toBe('');
        const warning = front({ unchecked });
        expect(warning).toContain('CHECK THIS YOURSELF ON KRAKEN NOW');
        expect(warning).toContain('Bought £9.97 of Bitcoin');
        expect(warning).toContain('I&#x27;ve checked');
        expect(front({ unchecked }, false)).not.toContain('I&#x27;ve checked');
    });

    it('says when it has stopped by itself', () => {
        expect(front({ lostOut: true })).toContain('reached a loss limit');
        expect(front({ halted: 'Kraken is unsure' })).toContain('Automatic trading has halted. Kraken is unsure.');
        expect(front({ problem: 'Kraken is busy.' })).toContain('Kraken is busy.');
    });
});

describe('one number', () => {
    const type = (draft: Draft, key: 'stop_loss' | 'max_loss', level: string) =>
        workedOut({ ...draft, levels: { ...draft.levels, [key]: level } }, key === 'stop_loss' ? 'signals' : 'amounts');

    it('works out a strategy for any stop-loss the server allows', () => {
        for (let loss = 1; loss <= 50; loss++) {
            const draft = type(draftOf(rules, ready), 'stop_loss', String(loss));
            expect(rulesOf(draft)).toEqual({ ...rules, ...signalsFrom(loss) });
            expect(draftOf(rulesOf(draft)!, ready)).toEqual({
                ...draft,
                levels: draftOf(rulesOf(draft)!, ready).levels,
            });
            const { trail, take_profit } = signalsFrom(loss);
            expect(trail ?? 51).toBeGreaterThan(loss);
            expect(take_profit).toBe(loss * 2);
        }
    });

    it('works out amounts the server allows for any loss limit it allows', () => {
        for (const limit of [1, 9, 10, 11, 20, 333, 10_000]) {
            const next = rulesOf(type(draftOf(rules, ready), 'max_loss', String(limit)));
            expect(next).toEqual({ ...rules, max_loss: limit, ...amountsFrom(limit) });
        }
        // The settings everyone starts with.
        expect(amountsFrom(20)).toEqual({ biggest_buy: 10, most_a_day: 20 });
        // Each costs 8% and the fees, which is 96p.
        expect(lossesToReach(20, 10, 8)).toBe(20);
    });

    it('stays in charge while it is half typed, and leaves the other half alone', () => {
        const mine = { ...rules, coins: ['ETH'], biggest_buy: 12, most_in_coins: 45 };
        const start = workedOut(draftOf(mine, ready), 'signals');
        for (const half of ['', '0', '8.5', '99']) {
            const draft = type(start, 'stop_loss', half);
            expect(draft.leads).toEqual({ signals: true, amounts: false });
            expect(draft.levels.take_profit).toBe('16');
            expect(rulesOf(draft)).toBeNull();
        }
        const after = type(type(start, 'stop_loss', ''), 'stop_loss', '12');
        expect(rulesOf(after)).toEqual({ ...mine, ...signalsFrom(12) });
    });

    it('is not in charge of anything chosen by hand', () => {
        const leads = (more: Partial<Rules>) => draftOf({ ...rules, ...signalsFrom(8), ...more }, ready).leads;
        expect(leads({})).toEqual({ signals: true, amounts: true });
        expect(leads({ greed: 60 })).toEqual({ signals: false, amounts: true });
        expect(leads({ stop_loss: 9 }).signals).toBe(false);
        expect(leads({ biggest_buy: 11 })).toEqual({ signals: true, amounts: false });

        const start = draftOf({ ...rules, ...signalsFrom(8) }, ready);
        const changed = byHand({ ...start, levels: { ...start.levels, trail: '9' } }, 'signals');
        expect(changed.leads).toEqual({ signals: false, amounts: true });
        const back = byHand({ ...changed, coins: [], levels: { ...start.levels, biggest_buy: '' } }, 'signals');
        expect(back.leads.signals).toBe(true);
    });

    it('is all there is to type until someone asks for the rest', () => {
        const simple = page({ rules: { ...rules, ...signalsFrom(8) } });
        expect(signals({ ...rules, ...signalsFrom(8) })).toMatch(/name="style" checked=""\/>Balanced/);
        expect(simple).toContain('About 20 losing trades in a row');
        expect(simple).toMatch(/Kept as cash<\/dt><dd>40%/);
        expect(simple).toMatch(/Ceiling for all live bots<\/dt><dd>£100\.00/);
        for (const id of ['biggest_buy', 'most_in_coins', 'fiat', 'trail', 'greed']) {
            expect(simple).not.toContain(`id="${id}"`);
        }
        const mine = page({ rules: { ...rules, biggest_buy: 11 } });
        // Between them, the two pages and what is under Advanced have every setting once.
        const everything = mine + signals(rules) + advanced(rules);
        for (const { key } of [...limits, ...buying, ...selling, average]) {
            expect(everything.split(`id="${key}"`)).toHaveLength(2);
        }
        expect(mine).toContain('You chose these by hand');
        expect(signals(rules)).not.toContain('checked=""/>Balanced');
        expect(mine.split('Work them out for me')).toHaveLength(2);
    });
});

describe('how it buys', () => {
    const start = (more: Partial<Rules>) => draftOf({ ...rules, ...signalsFrom(8), ...more }, ready);

    it('goes with everything else that follows the stop-loss', () => {
        const dips = buyingBy(start({}), 'dip');
        expect(rulesOf(dips)).toEqual({ ...rules, ...dipsFrom(8) });
        expect(dips.leads.signals).toBe(true);
        // A new stop-loss keeps buying the same way.
        const wider = workedOut({ ...dips, levels: { ...dips.levels, stop_loss: '12' } }, 'signals');
        expect(rulesOf(wider)).toEqual({ ...rules, ...dipsFrom(12) });
        expect(draftOf(rulesOf(wider)!, ready).leads.signals).toBe(true);
        expect(rulesOf(buyingBy(wider, 'rise'))).toEqual({ ...rules, ...signalsFrom(12) });
    });

    it('is put right with one press, leaving the rest as it was chosen', () => {
        // What everyone started with before, and a dip.
        const mine = start({ dip: 10, greed: 60, trail: null, take_profit: null });
        expect(clash(mine)).toBe('rise and dip');
        const rise = rulesOf(buyingBy(mine, 'rise'))!;
        expect(rise).toEqual({ ...rules, ...signalsFrom(8), greed: 60 });
        const dip = rulesOf(buyingBy(mine, 'dip'))!;
        expect(dip).toEqual({ ...rules, ...dipsFrom(8), dip: 10, greed: 60 });
        expect([rise, dip].map((one) => clash(draftOf(one, ready)))).toEqual([null, null]);

        // One way to take a gain is enough, so the other stays off.
        const trailing = start({ dip: 10, trail: 12, take_profit: null });
        expect(rulesOf(buyingBy(trailing, 'dip'))).toMatchObject({ trail: 12, take_profit: null });
    });

    it('says when it would miss most dips, and only then', () => {
        const dips = { above_average: null, dip: 7 };
        expect(clash(start(dips))).toBe('dip and average');
        expect(clash(buyingBy(start(dips), 'dip'))).toBeNull();
        expect(clash(start({ ...dips, sell_needs: 2 }))).toBeNull();
        expect(clash(start({ dip: 7, buy_needs: 2 }))).toBeNull();
        expect(clash(start({}))).toBeNull();
    });

    it('is the first choice on the page, with a button for each repair', () => {
        const follows = signals({ ...rules, ...signalsFrom(8) });
        expect(follows).toMatch(/name="way" checked=""\/>Follow a rise/);
        expect(follows).not.toContain('instead');
        expect(signals({ ...rules, ...dipsFrom(5) })).toMatch(/name="way" checked=""\/>Buy a dip/);
        const clashing = signals({ ...rules, dip: 10 });
        expect(clashing).toMatch(/name="way" checked=""\/>My own mix/);
        for (const words of ['may hardly ever buy', 'Follow a rise instead', 'Buy a dip instead']) {
            expect(clashing).toContain(words);
        }
        expect(signals({ ...rules, dip: 10, above_average: null })).toContain('Stop selling below its average');
    });
});

describe('the warning about past prices', () => {
    it('asks for a tick, and says what it is for', () => {
        const box = (agreed: boolean) =>
            renderToStaticMarkup(
                <LostBefore
                    warning={{ warned: 'This lost £20.', agreed, agree: () => {}, note: () => {} }}
                    not="Not saved yet"
                    anyway="save it"
                />,
            );
        expect(box(false)).toContain('Not saved yet. This lost £20. Tick the box to save it anyway.');
        expect(box(false)).toMatch(/type="checkbox" required=""\/>/);
        expect(box(true)).not.toContain('Tick the box');
        expect(box(true)).toContain('checked=""');
    });

    it('is not forgotten when the next press fails for another reason', () => {
        const warning = warningAfter(null, { lost: 'This lost £20.' }, 'these settings');
        expect(warning).toEqual({ about: 'these settings', why: 'This lost £20.' });
        expect(warningAfter(warning, { code: "That code didn't work." }, 'these settings')).toBe(warning);
        expect(warningAfter(null, { code: "That code didn't work." }, 'these settings')).toBeNull();
    });

    it('is about the settings that were tried last', () => {
        const before = { about: 'these settings', why: 'This lost £20.' };
        const after = warningAfter(before, { lost: 'This lost £5.' }, 'other settings');
        expect(after).toEqual({ about: 'other settings', why: 'This lost £5.' });
    });
});

const live = { id: 1, name: 'First bot', waiting: null, rules, coins };

describe('strategies', () => {
    const calm: Strategy = {
        id: 1,
        name: 'Calm',
        signals: {
            average_days: 50,
            above_average: 1,
            calm: 15,
            dip: null,
            greed: 75,
            wait_hours: 24,
            second_look: true,
            stop_loss: 8,
            below_average: 1,
            trail: null,
            take_profit: null,
            buy_needs: null,
            sell_needs: null,
        },
    };
    const dips: Strategy = { id: 2, name: 'Dips', signals: { ...calm.signals, above_average: null, dip: 7 } };
    const strategies = [calm, dips];

    it('change when to trade, never the coins or amounts', () => {
        const mine = { ...rules, coins: ['ETH'], biggest_buy: 12, max_loss: 34 };
        const after = withSignals(mine, dips.signals);
        expect(differences(mine, after, coins).map(({ key }) => key)).toEqual(['above_average', 'dip']);
    });

    it('fill in the form without saving, and say when saving changes both', () => {
        const same = page({ strategies, using: 1 });
        expect(same).not.toContain('changes both');
        expect(same).not.toContain('Save as a new one');
        expect(same).toContain('Saved');

        const filled = page({ strategies, using: 1, fill: 2 });
        expect(filled).toContain('At least this far below its 30-day high: off to 7%');
        expect(filled).toContain('Save settings');
        expect(filled).toContain('Automatic trading will use the strategy “Dips”.');
        expect(filled).toContain('until you save the settings');

        const suggestion = { id: 1, rules: { ...rules, stop_loss: 5 }, reasons: {} };
        const changed = page({ strategies, using: 1, suggestion });
        expect(changed).toContain('Automatic trading uses the strategy “Calm”, so this changes both.');
        expect(changed).toContain('Save as a new one');
        expect(changed).not.toContain('Save only the strategy');

        // Only amounts, so the strategy stays as it is.
        const amounts = { ...suggestion, rules: { ...rules, biggest_buy: 8 } };
        expect(page({ strategies, using: 1, suggestion: amounts })).not.toContain('changes both');
    });

    it('can be looked at but not changed by a view-only person', () => {
        const view = (canChange: boolean, most = 12) =>
            renderToStaticMarkup(
                <Strategies
                    ready={ready}
                    colours={null}
                    canChange={canChange}
                    hasTwoFactor
                    strategies={strategies}
                    using={{ 1: [live] }}
                    bots={{}}
                    most={most}
                    rules={rules}
                    findings={{ 2: [{ level: 'warn', field: 'dip', message: 'It may hardly ever buy.' }] }}
                    breakEven="1.6%"
                />,
            );
        expect(view(false)).toContain('Dips');
        expect(view(false)).toContain('It may hardly ever buy.');
        expect(view(false)).toContain('must rise about 1.6%');
        const changing = [
            'New strategy',
            'Compare on past prices',
            'Copy',
            'Edit name',
            'Delete',
            'Use it with real money',
        ];
        for (const words of changing) {
            expect(view(true)).toContain(words);
            expect(view(false)).not.toContain(words);
        }
        expect(view(true, 2)).not.toContain('New strategy');
        expect(view(true, 2)).toContain('You can keep 2 strategies');
    });

    const edit = (props: Partial<Parameters<typeof Editor>[0]> = {}) =>
        renderToStaticMarkup(
            <Editor
                strategies={strategies}
                ready={ready}
                rules={rules}
                onSaved={() => {}}
                onCancel={() => {}}
                {...props}
            />,
        );
    const saving = (shown: string) => shown.match(/<button class="button"([^>]*)>/)![1];

    it('can be made here from one number, starting with the stop-loss in use', () => {
        const made = edit({ rules: { ...rules, stop_loss: 13 } });
        expect(made).toContain('New strategy');
        expect(made).toMatch(/Careful.*Takes profit at 10%.*Stop-loss at 5%.*Balanced.*Bold.*Stop-loss at 12%/);
        expect(made).toMatch(/id="stop_loss"[^>]*value="13"/);
        // All of it is in the pictures, and can be changed under Advanced.
        for (const words of ['Down 13%', 'Up 26%', 'Drops 17%', '80-day average', 'Calm day', 'Not greedy']) {
            expect(made).toContain(words);
        }
        expect(made).toMatch(/aria-haspopup="dialog".*Advanced/);
        for (const { key } of [...buying, average]) {
            expect(made).not.toContain(`id="${key}"`);
        }
        // How much it may use belongs to each bot.
        expect(made).not.toContain('Max order');
        expect(saving(made)).not.toContain('disabled');
    });

    it('say when they were chosen by hand, and leave them alone', () => {
        const changed = edit({ strategy: dips });
        expect(changed).toContain('This is your own mix');
        expect(changed).toContain('7% below');
    });

    it('can be changed here, saying which practice bots follow them', () => {
        const changed = edit({ strategy: dips, bots: ['Slow', 'Steady'] });
        expect(changed).toContain('Change “Dips”');
        expect(changed).toContain('Practice bots use this strategy: Slow, Steady. They follow your changes');
        expect(saving(changed)).toContain('disabled');
        expect(edit({ strategy: dips })).not.toContain('ractice bot');
    });

    it('can be changed here while real money follows them, saying which bots change too', () => {
        const one = (using: boolean) =>
            renderToStaticMarkup(<One strategy={calm} canChange using={using ? [live] : []} />);
        expect(one(true)).toContain('</span>Change</button>');
        expect(one(true)).toContain('href="/settings/live-bots/1"');
        expect(one(true)).not.toContain('Use it with real money');
        expect(one(false)).toContain('</span>Change</button>');
        expect(one(false)).toContain('href="/settings/live-bots/1?strategy=1"');

        const second = { ...live, id: 2, name: 'Second bot' };
        const changed = edit({ strategy: calm, using: [live], hasTwoFactor: true });
        expect(changed).toContain('“First bot” follows this strategy with real money, so it changes too.');
        expect(changed).toContain('Check my protection');
        expect(changed).not.toContain('doesn&#x27;t change automatic trading');
        expect(edit({ strategy: calm, using: [live, second] })).toContain('“First bot”, “Second bot” follow this');
        expect(edit({ strategy: dips })).toContain('doesn&#x27;t change automatic trading');
    });

    it('are renamed right where the name is', () => {
        const name = (open: boolean) => renderToStaticMarkup(<Name strategy={calm} canChange open={open} />);
        expect(name(false)).toMatch(/<h2>.*Calm<\/h2><button[^>]*>.*Edit name/);
        expect(name(true)).toContain('value="Calm"');
        expect(name(true)).toContain('Save name');
        expect(name(true)).not.toContain('<h2>');
    });

    it('never offer to delete the one in use', () => {
        const one = (using: boolean) =>
            renderToStaticMarkup(<One strategy={calm} canChange using={using ? [live] : []} />);
        expect(one(true)).toMatch(/Used with real money by <a[^>]*>First bot<\/a>/);
        expect(one(true)).toContain('can&#x27;t be deleted');
        expect(one(true)).not.toContain('Delete it');
        expect(one(false)).toContain('Delete it');
    });

    it('are named when another one is exactly the same', () => {
        const copy = { ...calm, id: 3, name: 'Calm (2)' };
        expect(twin(rules, [...strategies, copy], 1)).toBe('Calm (2)');
        expect(twin(rules, strategies, 1)).toBeUndefined();
        expect(renderToStaticMarkup(<Warnings findings={[]} same="Calm (2)" />)).toContain('“Calm (2)”');
    });

    it('never say that no warnings means a gain', () => {
        const shown = renderToStaticMarkup(<Warnings findings={[]} breakEven="1.6%" />);
        expect(shown).toContain('must rise about 1.6%');
        expect(shown).toContain('Nothing here can tell you');
    });

    it('list only what is switched on', () => {
        const { buys, sells } = describeStrategy(dips.signals);
        expect(buys.map(({ key, value }) => [key, value])).toEqual([
            ['dip', '7% below'],
            ['calm', 'Under 1.5×'],
            ['greed', '75 or less'],
        ]);
        expect(sells.map(({ key, value }) => [key, value])).toEqual([
            ['stop_loss', 'Down 8%'],
            ['below_average', '1% below'],
        ]);
    });

    it('say how many triggers it takes', () => {
        const says = (more: Partial<Rules>) => {
            const { buysWhen, sellsWhen } = describeStrategy({ ...calm.signals, ...more });
            return [buysWhen, sellsWhen];
        };
        expect(says({})).toEqual(['Buys when all of these are true', 'Sells as soon as one of these happens']);
        expect(says({ buy_needs: 2, trail: 10, sell_needs: 2 })).toEqual([
            'Buys when any 2 of these are true',
            'Sells at the stop-loss, or when any 2 of the others happen',
        ]);
        expect(says({ calm: null, greed: null, below_average: null })).toEqual([
            'Buys when this is true',
            'Sells when this happens',
        ]);
        expect(says({ above_average: null, calm: null, greed: null })[0]).toBe('No buy triggers are on');
    });
});

const held: Holding = {
    code: 'XBT',
    name: 'Bitcoin',
    units: '0.00024',
    since: 1_800_000_000,
    boughtAt: '£40,400.0',
    paid: 10,
    worth: 9,
};
const real: LiveBot = {
    id: 1,
    name: 'First bot',
    on: true,
    lostOut: false,
    problem: null,
    strategy: 'Calm',
    waiting: null,
    coins: [coins[0]],
    holding: [],
    guards: [],
    nextCheck: null,
    suggested: false,
    made: null,
    rules,
    trades: [],
};

describe('live bots', () => {
    const bots = [
        { id: 1, name: 'First bot', strategy: 1 },
        { id: 2, name: 'Ether', strategy: 1 },
    ];
    const strategies = [{ id: 1, name: 'Calm', signals: rules }];

    it('each have their own page, and one alone needs no choosing', () => {
        expect(page()).not.toContain('aria-label="Live bots"');
        const second = page({ bots, bot: 2, buying: true });
        expect(second).toContain('“Ether” is on');
        expect(second).toMatch(/href="\/settings\/live-bots\/2"[^>]*aria-current="page"/);
        expect(second).toContain('href="/settings/live-bots/1"');
        expect(second).toContain('href="/settings/trading"');
        expect(botPage(2, 5)).toBe('/settings/live-bots/2?strategy=5');
    });

    it('say which others a change to a shared strategy reaches', () => {
        const suggestion = { id: 1, rules: { ...rules, stop_loss: 5 }, reasons: {} };
        const alone = page({ strategies, using: 1, suggestion, bots: [bots[0]] });
        expect(alone).not.toContain('follows this strategy with real money');
        expect(page({ strategies, using: 1, suggestion, bots })).toMatch(/“Ether”.*follows.*it changes/);
    });

    it('show what they may lose together, and one button that stops them all', () => {
        const all = (on: boolean, canChange = true) =>
            renderToStaticMarkup(
                <All
                    real={[{ ...real, on, holding: [held] }]}
                    together={{ maxLoss: 20, waiting: { maxLoss: 50, at: 1780000000 }, lostOut: false, halted: null }}
                    canChange={canChange}
                    hasTwoFactor
                />,
            );
        expect(all(true)).toContain('Stop all buying');
        expect(all(false)).not.toContain('Stop all buying');
        expect(all(false)).toContain('Stop everything completely');
        expect(all(true)).toContain('£20');
        expect(all(true)).toContain('That becomes £50');
        expect(all(true, false)).not.toContain('<button');
    });

    it('show how they are, what they follow, and what they made', () => {
        const one = (more: Partial<LiveBot>, halted = false) =>
            words(renderToStaticMarkup(<Live bot={{ ...real, ...more }} halted={halted} canChange />));
        const busy = one({ made: 2.5, holding: [held], nextCheck: 1_800_000_000 });
        for (const part of [
            'Real money',
            'On',
            'Strategy Calm',
            'fees Up £2.50',
            'so far Down £1.00',
            'Next check-in',
        ]) {
            expect(busy).toContain(part);
        }
        expect(busy).toContain('Stop buying');
        expect(one({ on: false })).toContain('Off');
        expect(one({ on: false, holding: [held] })).toContain('It still sells what it bought');
        expect(one({}, true)).toContain('Halted');
        expect(one({ problem: 'Kraken is busy.' })).toContain("The last check didn't finish. Kraken is busy.");
        expect(one({ suggested: true })).toContain('The assistant suggested some settings');
        const waiting = one({ waiting: { rules: { ...rules, biggest_buy: 15 }, at: 1_800_000_000 } });
        expect(waiting).toContain('Max order: £10 to £15');
        expect(waiting).toContain('Cancel these');
    });

    it('say what they did, why, and what they are waiting to hear', () => {
        const order = { time: 1_800_000_000, coin: 'XBT', name: 'Bitcoin', why: 'It was time.', note: null };
        const trades = [
            { ...order, id: 4, side: 'sell', amount: null },
            { ...order, id: 3, side: 'buy', amount: '£9.97', note: 'A quiet few hours.' },
            { ...order, id: 2, side: 'sell', amount: '£9.50' },
            { ...order, id: 1, side: 'buy', amount: '£9.10' },
        ];
        const done = words(renderToStaticMarkup(<Live bot={{ ...real, trades }} halted={false} canChange />));
        expect(done).toContain('Selling Bitcoin. Waiting for Kraken');
        expect(done).toContain('Bought £9.97 of Bitcoin');
        expect(done).toContain('A quiet few hours.');
        expect(done.indexOf('Earlier trades')).toBeLessThan(done.indexOf('£9.10'));
    });

    it('can be looked at but not changed by a view-only person', () => {
        const waiting = { rules: { ...rules, biggest_buy: 15 }, at: 1_800_000_000 };
        const bot = { ...real, id: 2, holding: [held], waiting };
        const shown = renderToStaticMarkup(<Live bot={bot} halted={false} canChange={false} />);
        expect(shown).not.toContain('<button');
        expect(shown).toContain('£40,400.0');
    });

    it('can be deleted only when switched off with nothing left, and never the first', () => {
        const one = (more: Partial<LiveBot>) =>
            renderToStaticMarkup(<Live bot={{ ...real, ...more }} halted={false} canChange />);
        expect(one({ id: 2, on: false })).toContain('Delete');
        expect(one({ id: 1, on: false })).not.toContain('Delete');
        expect(one({ id: 2, on: true })).not.toContain('Delete');
        expect(one({ id: 2, on: false, holding: [held] })).not.toContain('Delete');
    });
});

describe('practice bots', () => {
    const past: Past = {
        from: 1735689600,
        to: 1780000000,
        start: 2e10,
        made: 3e8,
        worst_fall: 1e8,
        trades: 9,
        good: 5,
        still_open: 0,
        stopped: null,
        kept: 2e8,
        kept_worst_fall: 3e8,
        by_hour: true,
    };
    const test: Verdict = {
        answer: 'not_enough_evidence',
        summary: 'Not enough evidence.',
        reasons: [],
        past,
        likely: null,
        tries: 1,
        checks: null,
    };
    const bot: Bot = {
        id: 1,
        name: 'Dips',
        strategy: 'Calm',
        strategyId: 1,
        buying: true,
        lostOut: false,
        problem: null,
        start: 200,
        value: 195.5,
        since: 1780000000,
        checked: null,
        coins: [coins[0]],
        holding: [held],
        test,
        changed: false,
        rules,
        trades: [],
    };
    const all = {
        colours: null,
        canChange: true,
        bots: [bot],
        real: [real],
        together: { maxLoss: null, waiting: null, lostOut: false, halted: null },
        hasTwoFactor: true,
        taken: ['XBT'],
        mostReal: 6,
        mostCash: null,
        coins,
        strategies: [{ id: 1, name: 'Calm', signals: rules }],
        rules,
    };
    const one = (more: Partial<Bot> = {}, canChange = true) =>
        renderToStaticMarkup(<OneBot bot={{ ...bot, ...more }} canChange={canChange} />);

    it('always say it is practice money, and how they are doing', () => {
        const page = one();
        for (const words of ['Practice', '£195.50', 'Down £4.50', 'Holding now', '0.00024 Bitcoin', 'Calm', 'Pause']) {
            expect(page).toContain(words);
        }
        const losing = one({ test: { ...test, answer: 'lost_money', summary: 'This lost £4.33.' } });
        expect(losing).toContain('This lost £4.33.');
        expect(one({ changed: true })).toContain('has changed since its test');
        expect(one({ buying: false })).toContain('Paused, only sells');
    });

    it('cannot be resumed past the loss limit, or changed by a view-only person', () => {
        const stopped = one({ buying: false, lostOut: true });
        expect(stopped).toContain('reached its loss limit');
        expect(stopped).not.toContain('Resume');
        expect(one({}, false)).not.toMatch(/Pause|Delete|with real money/);
    });

    it('start with practice money unless someone chooses otherwise', () => {
        const form = renderToStaticMarkup(<Create {...all} onAdded={() => {}} />);
        expect(form).toMatch(/<input type="radio"[^>]*checked=""[^>]*\/>\s*Practice money/);
        expect(form).toContain('Check protection');
    });

    it('are folded under their own heading, below the live ones, with the form out of sight', () => {
        const page = (canChange: boolean) => renderToStaticMarkup(<Trading {...all} canChange={canChange} />);
        const shown = words(page(true));
        expect(shown.indexOf('First bot')).toBeLessThan(shown.indexOf('Practice bots'));
        expect(shown.indexOf('Practice bots')).toBeLessThan(shown.indexOf('Dips'));
        expect(shown).toContain('They can never place an order.');
        expect(page(true)).toMatch(/<details class="bot practice-bot">/);
        expect(page(true)).not.toContain('Check protection');
        expect(page(true)).toContain('New bot');
        expect(page(false)).not.toContain('New bot');
        expect(renderToStaticMarkup(<Trading {...all} bots={[]} />)).not.toContain('Practice bots');
    });

    it('show trouble without being opened', () => {
        const top = (card: string) => card.slice(0, card.indexOf('</summary>'));
        expect(top(one({ lostOut: true }))).toContain('Reached its loss limit');
        expect(top(one({ problem: 'Kraken is busy.' }))).toContain('Last check didn');
    });
});

describe('the protection check', () => {
    const plan: Plan = {
        code: 'XBT',
        name: 'Bitcoin',
        amount: '£10.00',
        price: '£38,309.0',
        loss: { at: '£35,244.2', amount: '£0.95' },
        profit: { at: '£42,139.9', amount: '£0.83' },
        trail: null,
        together: null,
        breakEven: '£38,929.6',
    };
    const card = (more: Partial<Plan> = {}) =>
        renderToStaticMarkup(<Protection plans={[{ ...plan, ...more }]} />)
            .replace(/<[^>]*>/g, ' ')
            .replace(/\s+/g, ' ');

    it('says profit, loss and break even in words, in pounds', () => {
        expect(card()).toMatch(/Profit .*Loss .*Break even/);
        expect(card()).toContain('£0.83 at £42,139.9 £0.95 at £35,244.2 £38,929.6');
        expect(card()).toContain('after fees');
        expect(card({ profit: null })).toContain('Not set');
        expect(card({ profit: null, trail: 15 })).toContain('Sells 15% below its best price');
    });

    it('shows what the assistant would change and why, and says when it could not be asked', () => {
        const found = {
            summary: 'Nothing takes a gain yet.',
            rules: { ...rules, take_profit: 15 },
            reasons: { take_profit: 'So a rise is not given back.' },
        };
        const say = (advice: { found: typeof found | null; problem: string | null }) =>
            renderToStaticMarkup(<Advised advice={advice} rules={rules} coins={coins} onFill={() => {}} />);
        const page = say({ found, problem: null });
        for (const words of [
            'Nothing takes a gain yet.',
            'off to 15%',
            'So a rise is not given back.',
            'Fill these in',
        ]) {
            expect(page).toContain(words);
        }
        expect(say({ found: null, problem: "The assistant couldn't be asked." })).toContain('Check the figures above');
    });
});
