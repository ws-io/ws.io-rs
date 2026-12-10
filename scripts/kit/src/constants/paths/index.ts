import { Path } from '@kikiutils/shared/classes/path';

// Downstream, kit sits at scripts/kit.
// eslint-disable-next-line scripts-kit/restricted-syntax -- This is the constant the rule points to.
export const scriptsDir = new Path(import.meta.dir, '..', '..', '..', '..');
export const projectDir = scriptsDir.parent;
