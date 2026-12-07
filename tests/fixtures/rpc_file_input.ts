// Offline local RPC fixture: inspect input and consume it without inference.
export default function (pi: {
	on(event: "input", handler: (input: { text: string; images?: Array<{ data: string; mimeType: string }> }) => { action: "handled" }): void;
}) {
	pi.on("input", (input) => {
		const image = input.images?.[0];
		const matches = input.text === "large-file"
			? image?.data.length === 20 * 1024 * 1024 && !/[^A]/.test(image.data)
			: ["prompt", "steer", "follow_up"].includes(input.text) && image?.data === "AAECAwQ=";
		if (input.images?.length !== 1 || image?.mimeType !== "image/png" || !matches) {
			throw new Error("Unexpected file input in offline fixture");
		}
		return { action: "handled" };
	});
}
