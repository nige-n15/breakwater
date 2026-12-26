import { Link, useForm } from '@inertiajs/react';
import { useState } from 'react';

import { palette } from '../colours';
import Brand from '../components/Brand';
import CodeInput from '../components/CodeInput';
import Icon from '../components/Icon';
import Problem from '../components/Problem';

export default function SignInCode() {
    const form = useForm({ code: '' });
    const [recovery, setRecovery] = useState(false);

    return (
        <main className="page door" style={palette()}>
            <div className="panel">
                <Brand />
                <h1>Enter your code</h1>
                <form
                    onSubmit={(event) => {
                        event.preventDefault();
                        form.post('/login/code', { onError: () => form.reset('code') });
                    }}
                >
                    {form.errors.code && <Problem>{form.errors.code}</Problem>}
                    <CodeInput
                        key={String(recovery)}
                        label={recovery ? 'One of your recovery codes' : 'The 6 digits in your authenticator app'}
                        letters={recovery}
                        value={form.data.code}
                        onChange={(code) => form.setData('code', code)}
                    />
                    <button className="button" disabled={form.processing}>
                        <Icon shape="signIn" />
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
                        <Icon shape={recovery ? 'phone' : 'key'} />
                        {recovery ? 'Use my phone instead' : "I don't have my phone"}
                    </button>
                    <Link className="plain" href="/login">
                        <Icon shape="back" />
                        Start again
                    </Link>
                </p>
            </div>
        </main>
    );
}
