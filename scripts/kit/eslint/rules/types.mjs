/** The type checker of the type-aware lint the shared config sets up, which these rules need to tell execa, Command and Path values from look-alikes. */
export function getTypes(context) {
    const services = context.sourceCode.parserServices;
    if (!services?.program) throw new Error('scripts-kit rules need type-aware linting: set parserOptions.projectService, as createBaseConfigs from @kikiutils/eslint-config does.');
    const checker = services.program.getTypeChecker();
    const typeOf = (node) => services.getTypeAtLocation(node);
    return {
        /** The name of the class or type alias a value has, such as Command, ExecaMethod or Path. */
        nameOf: (node) => {
            const type = typeOf(node);
            return type.aliasSymbol?.getName() ?? type.getSymbol()?.getName();
        },
        /** The file an import source resolves to, or undefined when it does not resolve. */
        moduleFileOf: (node) => checker.getSymbolAtLocation(services.esTreeNodeToTSNodeMap.get(node))?.declarations?.[0]?.getSourceFile().fileName,
        returnsPromise: (node) => typeOf(node).getCallSignatures().some((signature) => checker.getAwaitedType(signature.getReturnType()) !== signature.getReturnType()),
    };
}
