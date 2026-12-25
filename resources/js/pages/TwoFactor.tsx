import { router, useForm } from '@inertiajs/react';
import { useState } from 'react';

import type { Colours } from '../colours';
import CodeInput from '../components/CodeInput';
import SettingsPage from '../components/SettingsPage';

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
        <>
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
                Set it up
            </button>
        </>
    );
}

function SetUp({ setup: { key, link, path, size } }: { setup: Setup }) {
    const form = useForm({ password: '', code: '' });
    const problem = form.errors.password ?? form.errors.code;
    return (
        <>
            <h2>1. Scan this with your authenticator app</h2>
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
                <a href={link}>On your phone now? Open the app</a>
            </p>
            <details>
                <summary>Can&apos;t scan it?</summary>
                <p>Type this key into the app:</p>
                <p className="key">{key.match(/.{1,4}/g)?.join(' ')}</p>
            </details>
            <h2>2. Check it works</h2>
            <form
                onSubmit={(event) => {
                    event.preventDefault();
                    form.put('/settings/two-factor', { onError: () => form.reset('code') });
                }}
            >
                {problem && (
                    <p role="alert" className="problem">
                        {problem}
                    </p>
                )}
                <CodeInput
                    label="The 6 digits in the app"
                    value={form.data.code}
                    onChange={(code) => form.setData('code', code)}
                />
                <label>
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
                    {form.processing ? 'Checking…' : 'Turn it on'}
                </button>
                <p className="note">Your other devices will need to sign in again.</p>
            </form>
        </>
    );
}

function NewCodes({ codes }: { codes: string[] }) {
    return (
        <section className="new-codes" aria-label="Recovery codes">
            <h2>Write these down now</h2>
            <p>Each one signs you in once if you lose your phone. They won&apos;t be shown again.</p>
            <ol>
                {codes.map((code) => (
                    <li key={code}>{code}</li>
                ))}
            </ol>
            <button className="quiet" onClick={() => window.print()}>
                Print
            </button>
        </section>
    );
}

function On({ left }: { left: number }) {
    return (
        <>
            <p className="is-on">✓ Two-step sign-in is on</p>
            <p>
                {left} recovery {left === 1 ? 'code' : 'codes'} left.
            </p>
            <WithCode
                title="Get new recovery codes"
                note="The old ones stop working."
                button="Get new codes"
                send={(form) => form.post('/settings/recovery-codes')}
            />
            <WithCode
                title="Turn it off"
                note="Your password alone will then be enough to sign in."
                button="Turn it off"
                send={(form) => form.delete('/settings/two-factor')}
            />
        </>
    );
}

type CodeForm = ReturnType<typeof useForm<{ code: string }>>;

function WithCode({
    title,
    note,
    button,
    send,
}: {
    title: string;
    note: string;
    button: string;
    send: (form: CodeForm) => void;
}) {
    const form = useForm({ code: '' });
    return (
        <details>
            <summary>{title}</summary>
            <form
                onSubmit={(event) => {
                    event.preventDefault();
                    send(form);
                    form.reset('code');
                }}
            >
                <p>{note}</p>
                {form.errors.code && (
                    <p role="alert" className="problem">
                        {form.errors.code}
                    </p>
                )}
                <CodeInput
                    label="The 6 digits in the app, or a recovery code"
                    letters
                    value={form.data.code}
                    onChange={(code) => form.setData('code', code)}
                />
                <button className="button" disabled={form.processing}>
                    {button}
                </button>
            </form>
        </details>
    );
}
