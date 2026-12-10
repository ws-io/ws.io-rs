import { antfu } from '@antfu/eslint-config';
import { createBaseConfigs } from '@kikiutils/eslint-config/base';
import { createScriptsConfigs } from '@kikiutils/scripts-kit/eslint';

export default antfu(
    {
        // scripts/kit is a subtree maintained in scripts-kit.
        ignores: ['scripts/kit/**'],
        // Rust TOML keeps Cargo's paired rustflags and template section layout.
        toml: false,
        typescript: true,
    },
    createBaseConfigs('bun', { tsconfigRootDir: import.meta.dirname }),
    createScriptsConfigs(),
);
