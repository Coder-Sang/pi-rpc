// Offline local RPC fixture: inspect input and consume it without inference.
export default function (pi: {
	on(event: "input", handler: (input: { text: string; images?: Array<{ data: string; mimeType: string }> }) => { action: "handled" }): void;
}) {
	pi.on("input", (input) => {
		const image = input.images?.[0];
		if (!["prompt", "steer", "follow_up"].includes(input.text) || !image ||
			image.mimeType !== "image/png" || image.data !== "AAECAwQ=") {
			throw new Error("Unexpected file input in offline fixture");
		}
		return { action: "handled" };
	});
}
