const vscode = require('vscode');
exports.activate = () => {
	console.log(`hello from the extension host, platform=${process.platform}, vscode=${vscode.version}`);
};
