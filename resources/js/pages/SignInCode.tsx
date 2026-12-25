import { Link, useForm } from '@inertiajs/react';
import { useState } from 'react';

import { palette } from '../colours';
import CodeInput from '../components/CodeInput';
import Edition from '../components/Edition';

export default function SignInCode() {
    const form = useForm({ code: '' });
    const [recovery, setRecovery] = useState(false);

    return (
        <main className="page door" style={palette()}>
            <p className="title">
                <b className="brand">Breakwater</b>
                <Edition />
            </p>
            <h1>Enter your code</h1>
            <form
                onSubmit={(event) => {
                    event.preventDefault();
                    form.post('/login/code', { onError: () => form.reset('code') });
                }}
            >
                {form.errors.code && (
                    <p role="alert" className="problem">
                        {form.errors.code}
                    </p>
                )}
                <CodeInput
                    key={String(recovery)}
                    label={recovery ? 'One of your recovery codes' : 'The 6 digits in your authenticator app'}
                    letters={recovery}
                    value={form.data.code}
                    onChange={(code) => form.setData('code', code)}
                />
                <button className="button" disabled={form.processing}>
                    {form.processing ? 'Signing in…' : 'Sign in'}
                </button>
            </form>
            <p className="else">
                <button
                    className="plain"
                    onClick={() => {
                        setRecovery(!recovery);
                        form.reset('code');
                        form.clearErrors();
                    }}
                >
                    {recovery ? 'Use my phone instead' : "I don't have my phone"}
                </button>
                <Link className="plain" href="/login">
                    Start again
                </Link>
            </p>
        </main>
    );
}
