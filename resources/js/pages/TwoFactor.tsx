import { router, useForm } from '@inertiajs/react';
import { useState } from 'react';

import type { Colours } from '../colours';
import CodeInput from '../components/CodeInput';
import Icon, { type Shape } from '../components/Icon';
import Problem from '../components/Problem';
import SettingsPage from '../components/SettingsPage';
import Summary from '../components/Summary';

export interface Setup {
    key: string;
    link: string;
    /** The QR code as an SVG path, and how many squares fit across. */
    path: string;
    size: number;
}

export interface Props {
    colours: Colours | null;
    on: boolean;
    /** Only while it is being set up. */
    setup: Setup | null;
    /** Recovery codes, shown once. */
    codes: string[] | null;
    left: number;
}

export default function TwoFactor({ colours, on, setup, codes, left }: Props) {
    return (
        <SettingsPage colours={colours} current="/settings/two-factor">
            <div className="steps">
                {codes && <NewCodes codes={codes} />}
                {on ? <On left={left} /> : setup ? <SetUp setup={setup} /> : <Off />}
            </div>
        </SettingsPage>
    );
}

function Off() {
    const [starting, setStarting] = useState(false);
    return (
        <section className="panel">
            <p>After your password, you type a code from your phone. A stolen password is then not enough to get in.</p>
            <p>You need an authenticator app, such as Google Authenticator or Apple&apos;s Passwords.</p>
            <button
                className="button"
                disabled={starting}
                onClick={() =>
                    router.post(
                        '/settings/two-factor',
                        {},
                        { onStart: () => setStarting(true), onFinish: () => setStarting(false) },
                    )
                }
            >
                <Icon shape="phone" />
                Set it up
            </button>
        </section>
    );
}

function SetUp({ setup: { key, link, path, size } }: { setup: Setup }) {
    const form = useForm({ password: '', code: '' });
    const problem = form.errors.password ?? form.errors.code;
    return (
        <>
            <section className="panel">
                <h2>
                    <Icon shape="scan" />
                    1. Scan this with your authenticator app
                </h2>
                {/* The white edge is part of the code: apps need it to find the squares. */}
                <svg
                    className="qr"
                    viewBox={`-4 -4 ${size + 8} ${size + 8}`}
                    role="img"
                    aria-label="QR code for your authenticator app"
                    shapeRendering="crispEdges"
                >
                    <path d={path} />
                </svg>
                <p>
                    <a className="plain" href={link}>
                        <Icon shape="out" />
                        On your phone now? Open the app
                    </a>
                </p>
                <details>
                    <Summary icon="help">Can&apos;t scan it?</Summary>
                    <p>Type this key into the app:</p>
                    <p className="secret">{key.match(/.{1,4}/g)?.join(' ')}</p>
                </details>
            </section>
            <section className="panel">
                <h2>
                    <Icon shape="done" />
                    2. Check it works
                </h2>
                <form
                    onSubmit={(event) => {
                        event.preventDefault();
                        form.put('/settings/two-factor', { onError: () => form.reset('code') });
                    }}
                >
                    {problem && <Problem>{problem}</Problem>}
                    <CodeInput
                        label="The 6 digits in the app"
                        value={form.data.code}
                        onChange={(code) => form.setData('code', code)}
                    />
                    <label>
                        <Icon shape="locked" />
                        Your Breakwater password
                        <input
                            type="password"
                            name="password"
                            autoComplete="current-password"
                            required
                            value={form.data.password}
                            onChange={(event) => form.setData('password', event.target.value)}
                        />
                    </label>
                    <button className="button" disabled={form.processing}>
                        <Icon shape="yes" />
                        {form.processing ? 'Checking…' : 'Turn it on'}
                    </button>
                    <p className="note">Your other devices will need to sign in again.</p>
                </form>
            </section>
        </>
    );
}

function NewCodes({ codes }: { codes: string[] }) {
    return (
        <section className="panel new-codes" aria-label="Recovery codes">
            <h2>
                <Icon shape="key" />
                Write these down now
            </h2>
            <p>Each one signs you in once if you lose your phone. They won&apos;t be shown again.</p>
            <ol>
                {codes.map((code) => (
                    <li key={code}>{code}</li>
                ))}
            </ol>
            <button className="quiet" onClick={() => window.print()}>
                <Icon shape="print" />
                Print
            </button>
        </section>
    );
}

function On({ left }: { left: number }) {
    return (
        <section className="panel">
            <p className="state">
                <Icon shape="done" />
                Two-step sign-in is on
            </p>
            <p>
                {left} recovery {left === 1 ? 'code' : 'codes'} left.
            </p>
            <WithCode
                icon="key"
                title="Get new recovery codes"
                note="The old ones stop working."
                button="Get new codes"
                send={(form) => form.post('/settings/recovery-codes')}
            />
            <WithCode
                icon="off"
                title="Turn it off"
                note="Your password alone will then be enough to sign in."
                button="Turn it off"
                send={(form) => form.delete('/settings/two-factor')}
            />
        </section>
    );
}

type CodeForm = ReturnType<typeof useForm<{ code: string }>>;

function WithCode({
    icon,
    title,
    note,
    button,
    send,
}: {
    icon: Shape;
    title: string;
    note: string;
    button: string;
    send: (form: CodeForm) => void;
}) {
    const form = useForm({ code: '' });
    return (
        <details>
            <Summary icon={icon}>{title}</Summary>
            <form
                onSubmit={(event) => {
                    event.preventDefault();
                    send(form);
                    form.reset('code');
                }}
            >
                <p>{note}</p>
                {form.errors.code && <Problem>{form.errors.code}</Problem>}
                <CodeInput
                    label="The 6 digits in the app, or a recovery code"
                    letters
                    value={form.data.code}
                    onChange={(code) => form.setData('code', code)}
                />
                <button className="button" disabled={form.processing}>
                    <Icon shape={icon} />
                    {button}
                </button>
            </form>
        </details>
    );
}
