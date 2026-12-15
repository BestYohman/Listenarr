namespace Listenarr.Application.Audiobooks.Contracts;

public interface ILibraryDestinationMutationGuard
{
    Task<string?> GetBlockingReasonAsync(
        string destinationPath,
        CancellationToken cancellationToken = default);

    /// <summary>
    /// As <see cref="GetBlockingReasonAsync"/>, for a book whose files already lie in the folder and stay
    /// there. Loose books share their author's folder, so another book in it does not block the new one.
    /// </summary>
    Task<string?> GetInPlaceBlockingReasonAsync(
        string folderPath,
        CancellationToken cancellationToken = default);
}
